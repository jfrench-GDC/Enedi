//! The documents the studio edits: a scenario graph and a rules book.
//!
//! These are the same shapes the browser editors already save. Nothing here is
//! written to disk; Check only looks at the copy in the window.

use std::collections::{BTreeMap, HashMap, HashSet};

use rune::{Drag, Phase, Player, PointerPress, TextEdit};
use rune_kit::NumberFieldState;
use rune_kit::shell::PaneState;
use serde::{Deserialize, Serialize};

#[path = "rulebook_model.rs"]
mod rulebook;
pub use rulebook::{EntryFields, EntryKind, LANDS_ON, RuleField, SHAPES};

/// One-shot toast: top-center pill that fades away.
#[derive(Clone, Debug)]
pub struct FlashNotice {
    pub text: String,
    pub at: web_time::Instant,
    pub seq: u64,
}

/// Where the window is. Play setup, the player desk, and the GM desk live here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Home,
    Play,
    Library,
    Board,
    Rules,
    Exchange,
    News,
    Custom,
    Assets,
    /// Drive / local pack → review queue → scenario import.
    PackImport,
    /// Who sits at this machine, and which model the next table asks.
    Account,
    /// The live player or GM desk. The table engine stays the server.
    Desk,
    /// Admin: Enedi accounts.
    Users,
    /// Admin: community store submissions and reports.
    Review,
}

/// Which shelf of the shop is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShopSection {
    Scenarios,
    Rules,
    Assets,
}

/// Which shelf of the asset library is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetKind {
    Shelf,
    Sfx,
    Music,
    Amb,
    Art,
    Portraits,
    Locations,
    Icons,
    Docs,
}

/// The GM workspace's own controls. The world itself is `Studio::gm_world`.
pub struct GmScreen {
    /// Story, Table, Combat, Map, Battle, Notes, Tables, Sound, or Show.
    pub stage: String,
    /// The entity open in the inspector: (kind, id).
    pub pick: Option<(String, String)>,
    pub search: TextEdit,
    pub closed: std::collections::HashSet<String>,
    pub amount: TextEdit,
    pub condition: TextEdit,
    pub fact: TextEdit,
    pub formula: TextEdit,
    pub public_roll: bool,
    pub note: Option<String>,
    pub note_title: TextEdit,
    pub note_body: TextEdit,
    pub sticky: TextEdit,
    pub table_edit: Option<String>,
    pub table_name: TextEdit,
    pub table_rows: TextEdit,
    pub show_title: TextEdit,
    pub show_text: TextEdit,
    pub set_name: TextEdit,
    pub marker: TextEdit,
    /// The place whose battle map is open; empty follows the party.
    pub battle_at: String,
    /// Move, Reveal, Hide, or Measure.
    pub battle_tool: String,
    pub battle_token: Option<String>,
    pub measure: Option<(i64, i64)>,
    pub measured: Option<String>,
    pub shop_size: i64,
}

impl Default for GmScreen {
    fn default() -> Self {
        Self {
            stage: "story".into(),
            pick: None,
            search: TextEdit::new(""),
            closed: ["bestiary", "library", "kit_items"]
                .into_iter()
                .map(String::from)
                .collect(),
            amount: TextEdit::new("1"),
            condition: TextEdit::new(""),
            fact: TextEdit::new(""),
            formula: TextEdit::new("1d20"),
            public_roll: false,
            note: None,
            note_title: TextEdit::new(""),
            note_body: TextEdit::new(""),
            sticky: TextEdit::new(""),
            table_edit: None,
            table_name: TextEdit::new(""),
            table_rows: TextEdit::new(""),
            show_title: TextEdit::new(""),
            show_text: TextEdit::new(""),
            set_name: TextEdit::new(""),
            marker: TextEdit::new(""),
            battle_at: String::new(),
            battle_tool: "move".into(),
            battle_token: None,
            measure: None,
            measured: None,
            shop_size: 5,
        }
    }
}

/// Which face of the live table is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeskFace {
    Player,
    Gm,
}

/// Who is at the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Company {
    Solo,
    Group,
}

/// Who runs the session. Solo play is the AI GM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guide {
    Ai,
    Human,
}

/// A table the home screen can set. It does not start the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TablePlan {
    pub company: Option<Company>,
    pub guide: Guide,
    pub scenario: Option<String>,
}

/// The scenario board's outline, in the same order as the browser editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Locations,
    People,
    Items,
    Weapons,
    Flow,
    Sheets,
    Stats,
}

impl Section {
    pub fn index(self) -> usize {
        match self {
            Section::Locations => 0,
            Section::People => 1,
            Section::Items => 2,
            Section::Weapons => 3,
            Section::Flow => 4,
            Section::Sheets => 5,
            Section::Stats => 6,
        }
    }

    pub fn from_index(index: usize) -> Section {
        match index {
            0 => Section::Locations,
            1 => Section::People,
            2 => Section::Items,
            3 => Section::Weapons,
            4 => Section::Flow,
            5 => Section::Sheets,
            _ => Section::Stats,
        }
    }
}

/// One destination on the authoring rail, in the order a blank ruleset is built.
/// `ALL` is the original four tools the shelf and the build guide still treat as the working set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesignTool {
    Overview,
    Engine,
    Values,
    Characters,
    Kit,
    World,
    Table,
    Book,
    Scenario,
    TryIt,
    Review,
    GmDesk,
}

impl DesignTool {
    pub const ALL: [DesignTool; 4] = [
        DesignTool::Table,
        DesignTool::Kit,
        DesignTool::Engine,
        DesignTool::World,
    ];

    /// The twelve authoring destinations, in the order the rail shows them.
    pub const ORDER: [DesignTool; 12] = [
        DesignTool::Overview,
        DesignTool::Book,
        DesignTool::Engine,
        DesignTool::Values,
        DesignTool::Characters,
        DesignTool::Kit,
        DesignTool::World,
        DesignTool::Table,
        DesignTool::Scenario,
        DesignTool::GmDesk,
        DesignTool::TryIt,
        DesignTool::Review,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DesignTool::Overview => "Overview",
            DesignTool::Engine => "Engine",
            DesignTool::Values => "Engine values",
            DesignTool::Characters => "Characters",
            DesignTool::Kit => "Kit",
            DesignTool::World => "World",
            DesignTool::Table => "Table Designer",
            DesignTool::Book => "Book",
            DesignTool::Scenario => "Scenario",
            DesignTool::TryIt => "Try It",
            DesignTool::Review => "Review",
            DesignTool::GmDesk => "GM desk",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            DesignTool::Overview => "nav-design-overview",
            DesignTool::Engine => "nav-design-engine",
            DesignTool::Values => "nav-design-values",
            DesignTool::Characters => "nav-design-characters",
            DesignTool::Kit => "nav-design-kit",
            DesignTool::World => "nav-design-world",
            DesignTool::Table => "nav-design-table",
            DesignTool::Book => "nav-design-book",
            DesignTool::Scenario => "nav-design-scenario",
            DesignTool::TryIt => "nav-design-try",
            DesignTool::Review => "nav-design-review",
            DesignTool::GmDesk => "nav-design-gm",
        }
    }

    /// What the ruleset picker says while no ruleset is open in this tool.
    pub fn pick_line(self) -> &'static str {
        match self {
            DesignTool::Overview => {
                "Pick a ruleset to see its map: what it runs, and where each part lives."
            }
            DesignTool::Engine => "Pick a ruleset to read the procedures it runs.",
            DesignTool::Values => {
                "Pick a ruleset to read the numbers and switches its procedures use."
            }
            DesignTool::Characters => "Pick a ruleset to bind the characters it ships.",
            DesignTool::Kit => {
                "Pick a ruleset to build its kit: items, people, enemies, puzzles and cards."
            }
            DesignTool::World => "Pick a ruleset to write its climates, clocks and triggers.",
            DesignTool::Table => {
                "Pick a ruleset to lay out its player and GM screens, dice and waiting room."
            }
            DesignTool::Book => "Pick a ruleset to read the book a player uses at the table.",
            DesignTool::Scenario => "Pick a ruleset to see the scenarios that run on it.",
            DesignTool::TryIt => "Pick a ruleset to run one of its procedures.",
            DesignTool::Review => "Pick a ruleset to see what is ready and what is still missing.",
            DesignTool::GmDesk => "Pick a ruleset to open its scenes and start a live desk.",
        }
    }
}

/// What the inspector is bound to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    None,
    Scenario(String),
    StatsOverview,
    Playthrough(String),
    Place(String),
    Feature {
        place: String,
        id: String,
    },
    Person(String),
    Item(String),
    Fact(String),
    Aim(usize),
    Threat(String),
    Sheet(String),
    Entry {
        book: String,
        chapter: String,
        id: String,
    },
    /// A block on a ruleset's player or GM screen.
    ScreenBlock {
        face: String,
        id: String,
    },
    /// A template in the open ruleset's Kit.
    KitEntry {
        kind: String,
        id: String,
    },
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Sound {
    pub file: String,
    pub gain: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Check {
    pub ability: String,
    pub tag: String,
    pub dc: String,
    pub partial: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Prose {
    pub fail: String,
    pub partial: String,
    pub open: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Feature {
    pub id: String,
    pub name: String,
    pub text: String,
    pub words: String,
    pub hidden: bool,
    pub check: Check,
    pub prose: Prose,
    pub fail_sound: Sound,
    pub partial_sound: Sound,
    pub open_sound: Sound,
    /// Item that must be carried to attempt the check.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub requires_item: String,
    /// Item that must be taken / cleared before the feature can open.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub blocked_by: String,
    /// What a look shows once the `blocked_by` item has been taken.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text_unblocked: String,
    /// Encounter id to wake on a successful open.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub wake_encounter: String,
}

/// Draft cue that turns one ambience bed on or off.
///
/// The scenario file keeps the bed's file and gain. A cue lives in the studio
/// draft: `event` is a clock beat, an exit, or a feature result from
/// [`scenario_events`], `state` is `on` or `off`, and `fade` is `in`, `out`,
/// or `instant`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BedTrigger {
    pub event: String,
    pub state: String,
    pub fade: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Layer {
    pub file: String,
    pub gain: String,
    pub triggers: Vec<BedTrigger>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ClockBeat {
    pub after_round: String,
    pub verb: String,
    pub encounter: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub climate: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub stinger: String,
    /// Probability 0–1 or percent >1, or empty for always.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub chance: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub miss_text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rounds: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub event: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ability: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Door {
    pub to: String,
    pub locked: bool,
    /// Ruleset Kit puzzle template this lock was stamped from, when set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub template_id: String,
    /// Item id that unlocks (OR with force / puzzle when those are set).
    pub opens_with: String,
    /// Feature id that must be examined open (`requires_feature_open`).
    pub opens_with_feature: String,
    /// Scenario fact that must be known (AND with other requirements when alone
    /// with an item; part of `any` when force/puzzle also apply).
    pub requires_fact: String,
    pub hint: String,
    pub force: bool,
    pub force_label: String,
    pub force_ability: String,
    pub force_tag: String,
    pub force_dc: String,
    pub force_partial: String,
    pub force_cost_ability: String,
    pub force_cost: String,
    pub force_fail: String,
    pub force_partial_line: String,
    pub force_success: String,
    pub force_partial_damage: String,
    pub force_fail_damage: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub description: String,
    pub exits: Vec<String>,
    pub features: Vec<Feature>,
    pub ambience: String,
    pub ambience_gain: String,
    /// On/off cues for the place's primary ambience bed.
    pub ambience_triggers: Vec<BedTrigger>,
    pub layers: Vec<Layer>,
    pub music: String,
    pub music_gain: String,
    pub surface: String,
    pub clock: Vec<ClockBeat>,
    /// New-shaped entity clocks (schedule/progress). Empty when using legacy `clock`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clocks: Vec<serde_json::Value>,
    pub climate: String,
    /// `modifies` from the scenario, kept as JSON text.
    pub environment: String,
    pub doors: Vec<Door>,
}

pub const NPC_LINES: &[&str] = &[
    "ask",
    "stay",
    "plea_success",
    "plea_fail",
    "knife_resolve",
    "knife_force",
    "knife_force_fail",
    "knife_hold",
    "knife_fail",
];

/// How a person's item can be won: he mentions it when questioned
/// (`revealed_by`), then an ask (a pool ability), then a force.
/// Authored as `knife: {revealed_by, ask: {ability, cost}, force: {ability, dc, cost,
/// needs_refusal}}`. All blank means the scenario keeps the engine's old pair
/// (free Insight ask, Finesse take) and no `knife` block is written.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct KnifeRoutes {
    /// The talk topic whose reply makes him mention the item (`ask` = the
    /// question). Blank offers the routes from the start.
    pub revealed_by: String,
    pub ask_ability: String,
    pub ask_cost: String,
    pub force_ability: String,
    pub force_dc: String,
    pub force_cost: String,
    /// The force route stays shut until the ask has been refused.
    pub force_needs_refusal: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// Ruleset Kit template this instance was stamped from, when set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub template_id: String,
    pub personality: String,
    pub motivations: String,
    pub place: String,
    pub portrait: String,
    pub knowledge: String,
    pub relationships: String,
    pub reacts_to: String,
    pub plea_dc: String,
    pub knife_dc: String,
    /// The ask-then-force routes for the item this person carries.
    #[serde(default)]
    pub knife: KnifeRoutes,
    /// Spoken lines, including the standard keys and any the file adds.
    pub lines: Vec<(String, String)>,
    /// A sound for each line key. Empty file means silence.
    pub sounds: Vec<(String, Sound)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clocks: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    /// Ruleset Kit template this instance was stamped from, when set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub template_id: String,
    /// A place id, or empty when the item is not on the board yet.
    pub at: String,
    pub feature: String,
    pub kind: String,
    pub tucked: bool,
    /// Light it gives while burning (0 when it is no light source).
    #[serde(default, skip_serializing_if = "is_zero_light")]
    pub light: i64,
    /// `Some(false)` when the scenario has it start put out; lit otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lit: Option<bool>,
    /// Matches, tinder: carrying it lets the player light a put-out flame.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kindles: bool,
    /// Where the party finds it, when the scenario says.
    pub note: String,
    pub text: String,
    pub journal: String,
    pub discovers: String,
    pub effect: String,
    pub abilities: String,
    pub read_sound: Sound,
    pub take_sound: Sound,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clocks: Vec<serde_json::Value>,
}

impl Item {
    /// Weapons, tools, and improvised gear. The editor keeps these off the key-item list.
    pub fn is_gear(&self) -> bool {
        matches!(self.kind.as_str(), "weapon" | "tool" | "improvised")
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Fact {
    pub id: String,
    pub text: String,
    pub gm_only: bool,
    pub known_by: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Aim {
    /// Position in the original document, independent of the draft order.
    pub origin: Option<usize>,
    pub name: String,
    pub description: String,
    /// `start` or `noticed`.
    pub when: String,
    /// A fact the player must know before the aim shows (blank = no gate).
    pub requires_fact: String,
    /// The fact that rewords the aim, and the wording it then shows (D-036).
    pub update_fact: String,
    pub update_text: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Threat {
    pub id: String,
    pub name: String,
    pub trigger: String,
    pub note: String,
    pub place: String,
    /// JSON array of enemy rows; each may carry `template_id`.
    pub enemies: String,
    pub reward: String,
}

/// One region on a kit card face — title, art, stats, ability body, etc.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CardSlot {
    pub id: String,
    pub label: String,
    /// Template field to paint: `name`, `kind`, `art`, `text`, `abilities`, `hp`, …
    pub bind: String,
    /// Position as fractions of the card (0–1).
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Default for CardSlot {
    fn default() -> Self {
        Self {
            id: "title".into(),
            label: "Title".into(),
            bind: "name".into(),
            x: 0.08,
            y: 0.06,
            w: 0.84,
            h: 0.08,
        }
    }
}

/// Layout for how a kit kind looks as a playable / reference card.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CardFace {
    pub id: String,
    pub kind: String,
    pub label: String,
    /// Design size in points (preview scales to fit).
    pub w: f32,
    pub h: f32,
    pub slots: Vec<CardSlot>,
}

impl Default for CardFace {
    fn default() -> Self {
        Self {
            id: "items".into(),
            kind: "items".into(),
            label: "Item card".into(),
            w: 240.0,
            h: 336.0,
            slots: Vec::new(),
        }
    }
}

/// Declared kit library on a ruleset (Items, Spells, Species, …).
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct KitKindSpec {
    pub id: String,
    pub label: String,
    /// Built-in editor surface: items | npcs | enemies | puzzles | tokens | generic.
    #[serde(default = "kit_editor_generic")]
    pub editor: String,
    /// Field keys shown in the generic editor / card binds.
    #[serde(default)]
    pub fields: Vec<String>,
    #[serde(default)]
    pub builtin: bool,
}

fn kit_editor_generic() -> String {
    "generic".into()
}

impl Default for KitKindSpec {
    fn default() -> Self {
        Self {
            id: "items".into(),
            label: "Items".into(),
            editor: "items".into(),
            fields: vec![
                "kind".into(),
                "effect".into(),
                "abilities".into(),
                "light".into(),
                "lit".into(),
                "kindles".into(),
                "notes".into(),
                "text".into(),
                "art".into(),
            ],
            builtin: true,
        }
    }
}

/// Reusable content templates on a ruleset (sibling of Engine / Screens).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct RulesKit {
    /// Ordered libraries for this ruleset. Empty → built-in five.
    #[serde(default)]
    pub kinds: Vec<KitKindSpec>,
    #[serde(default)]
    pub items: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub npcs: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub enemies: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub puzzles: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub tokens: BTreeMap<String, serde_json::Value>,
    /// Custom libraries (spells, species, …) keyed by kind id.
    #[serde(default)]
    pub tables: BTreeMap<String, BTreeMap<String, serde_json::Value>>,
    /// Card face layouts keyed by face id (usually the kit kind).
    #[serde(default)]
    pub faces: BTreeMap<String, CardFace>,
}

impl RulesKit {
    pub const KINDS: &'static [(&'static str, &'static str)] = &[
        ("items", "Items"),
        ("cards", "Cards"),
        ("npcs", "NPCs"),
        ("enemies", "Enemies"),
        ("puzzles", "Puzzles"),
        ("tokens", "Tokens"),
    ];

    pub fn kind_specs(&self) -> Vec<KitKindSpec> {
        if self.kinds.is_empty() {
            Self::KINDS
                .iter()
                .map(|(id, label)| KitKindSpec {
                    id: (*id).into(),
                    label: (*label).into(),
                    editor: (*id).into(),
                    fields: Vec::new(),
                    builtin: true,
                })
                .collect()
        } else {
            self.kinds.clone()
        }
    }

    pub fn kind_label(&self, kind: &str) -> String {
        self.kind_specs()
            .into_iter()
            .find(|spec| spec.id == kind)
            .map(|spec| spec.label)
            .unwrap_or_else(|| kind.replace('-', " "))
    }

    pub fn kind_editor(&self, kind: &str) -> String {
        self.kind_specs()
            .into_iter()
            .find(|spec| spec.id == kind)
            .map(|spec| spec.editor)
            .unwrap_or_else(|| {
                if Self::KINDS.iter().any(|(id, _)| *id == kind) {
                    kind.to_string()
                } else {
                    "generic".into()
                }
            })
    }

    pub fn kind_fields(&self, kind: &str) -> Vec<String> {
        self.kind_specs()
            .into_iter()
            .find(|spec| spec.id == kind)
            .map(|spec| spec.fields)
            .unwrap_or_default()
    }

    pub fn has_kind(&self, kind: &str) -> bool {
        self.kind_specs().iter().any(|spec| spec.id == kind)
    }

    pub fn table(&self, kind: &str) -> &BTreeMap<String, serde_json::Value> {
        match kind {
            "items" => &self.items,
            "npcs" => &self.npcs,
            "enemies" => &self.enemies,
            "puzzles" => &self.puzzles,
            "tokens" => &self.tokens,
            other => {
                if let Some(table) = self.tables.get(other) {
                    table
                } else {
                    empty_kit_table()
                }
            }
        }
    }

    pub fn table_mut(&mut self, kind: &str) -> &mut BTreeMap<String, serde_json::Value> {
        match kind {
            "items" => &mut self.items,
            "npcs" => &mut self.npcs,
            "enemies" => &mut self.enemies,
            "puzzles" => &mut self.puzzles,
            "tokens" => &mut self.tokens,
            other => self.tables.entry(other.to_string()).or_default(),
        }
    }

    pub fn face_for(&self, kind: &str) -> Option<&CardFace> {
        self.faces
            .get(kind)
            .or_else(|| self.faces.values().find(|face| face.kind == kind))
    }

    pub fn face_for_mut(&mut self, kind: &str) -> Option<&mut CardFace> {
        if self.faces.contains_key(kind) {
            return self.faces.get_mut(kind);
        }
        let id = self
            .faces
            .iter()
            .find(|(_, face)| face.kind == kind)
            .map(|(id, _)| id.clone());
        id.and_then(|id| self.faces.get_mut(&id))
    }
}

fn empty_kit_table() -> &'static BTreeMap<String, serde_json::Value> {
    use std::sync::OnceLock;
    static EMPTY: OnceLock<BTreeMap<String, serde_json::Value>> = OnceLock::new();
    EMPTY.get_or_init(BTreeMap::new)
}

fn valid_kit_entry_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > 40 {
        return false;
    }
    if let Some(first) = bytes.first() {
        if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
            return false;
        }
    }
    bytes
        .iter()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

fn free_kit_table_id(table: &BTreeMap<String, serde_json::Value>, base: &str) -> String {
    let mut stem = base.trim().trim_matches('-');
    if stem.is_empty() || !valid_kit_entry_id(stem) {
        stem = "copy";
    }
    if !table.contains_key(stem) {
        return stem.into();
    }
    for n in 2..=999 {
        let candidate = format!("{stem}-{n}");
        if !table.contains_key(&candidate) {
            return candidate;
        }
    }
    format!("{stem}-999")
}

/// Palette of slots authors can place on a kit card face.
pub fn card_slot_catalog() -> Vec<(&'static str, &'static str, &'static str, f32, f32)> {
    // id, label, bind, default w, default h
    vec![
        ("kicker", "Kicker", "kind", 0.5, 0.05),
        ("title", "Title", "name", 0.84, 0.08),
        ("art", "Art", "art", 0.84, 0.32),
        ("cost", "Cost", "abilities.0.cost", 0.84, 0.06),
        ("check", "Check", "abilities.0.check", 0.84, 0.06),
        ("body", "Body", "text", 0.84, 0.18),
        ("abilities", "Abilities", "abilities", 0.84, 0.22),
        ("effect", "Effect", "effect", 0.84, 0.14),
        ("stats", "Stats", "stats", 0.84, 0.08),
        ("resist", "Resist", "resist", 0.84, 0.08),
        ("vuln", "Vuln", "vuln", 0.84, 0.08),
        ("attacks", "Attack table", "attack_table", 0.84, 0.18),
        ("marks", "Weak points", "weak_points", 0.84, 0.14),
        ("hp", "HP", "hp", 0.4, 0.06),
        ("ac", "AC", "ac", 0.4, 0.06),
        ("damage", "Damage", "damage", 0.4, 0.06),
        ("tier", "Tier", "tier", 0.4, 0.05),
        ("notes", "Notes", "notes", 0.84, 0.12),
        ("tags", "Tags", "kind", 0.5, 0.05),
        ("footer", "Footer", "id", 0.4, 0.05),
        (
            "cost2",
            "Cost (2nd ability)",
            "abilities.1.cost",
            0.84,
            0.06,
        ),
        (
            "check2",
            "Check (2nd ability)",
            "abilities.1.check",
            0.84,
            0.06,
        ),
        (
            "cost3",
            "Cost (3rd ability)",
            "abilities.2.cost",
            0.84,
            0.06,
        ),
        (
            "check3",
            "Check (3rd ability)",
            "abilities.2.check",
            0.84,
            0.06,
        ),
    ]
}

/// Bind targets for card slot picker: catalog, ability indices, and kind fields.
pub fn card_slot_bind_options(kind_fields: &[String]) -> Vec<(String, String)> {
    use std::collections::BTreeSet;
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for (_, label, bind, _, _) in card_slot_catalog() {
        let bind = bind.to_string();
        if seen.insert(bind.clone()) {
            out.push((label.to_string(), bind));
        }
    }
    for i in 0..3 {
        for (suffix, label) in [("cost", "cost"), ("check", "check"), ("name", "name")] {
            let bind = format!("abilities.{i}.{suffix}");
            if seen.insert(bind.clone()) {
                let human = format!("Ability {} {label}", i + 1);
                out.push((human, bind));
            }
        }
    }
    for field in [
        "name", "id", "art", "notes", "kind", "text", "effect", "summary", "tags",
    ] {
        if seen.insert(field.to_string()) {
            out.push((field.to_string(), field.to_string()));
        }
    }
    for field in kind_fields {
        let key = field.trim();
        if key.is_empty() {
            continue;
        }
        if seen.insert(key.to_string()) {
            let label = key.replace('_', " ");
            out.push((label, key.to_string()));
        }
    }
    out
}

pub fn parse_kind_fields_list(raw: &str) -> Vec<String> {
    raw.split([',', '\n'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn slot(id: &str, label: &str, bind: &str, x: f32, y: f32, w: f32, h: f32) -> CardSlot {
    CardSlot {
        id: id.into(),
        label: label.into(),
        bind: bind.into(),
        x,
        y,
        w,
        h,
    }
}

pub(crate) fn parse_tag_map(raw: &str) -> serde_json::Map<String, serde_json::Value> {
    let mut out = serde_json::Map::new();
    if raw.trim().is_empty() {
        return out;
    }
    if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw) {
        for (key, value) in map {
            let n = value
                .as_i64()
                .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()));
            if let Some(n) = n {
                out.insert(key, n.into());
            }
        }
        return out;
    }
    for part in raw.split(|c| c == ',' || c == '\n' || c == '·') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let (key, amount) = if let Some((k, v)) = part.split_once(':') {
            (k.trim(), v.trim())
        } else {
            let mut bits = part.split_whitespace();
            match (bits.next(), bits.next()) {
                (Some(k), Some(v)) => (k, v),
                _ => continue,
            }
        };
        if let Ok(n) = amount.parse::<i64>() {
            out.insert(key.to_string(), n.into());
        }
    }
    out
}

fn format_tag_map(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Object(map) => map
            .iter()
            .map(|(key, value)| format!("{key}: {value}"))
            .collect::<Vec<_>>()
            .join("\n"),
        serde_json::Value::String(text) => text.clone(),
        _ => String::new(),
    }
}

fn format_id_list(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Array(rows) => rows
            .iter()
            .filter_map(|row| row.as_str())
            .collect::<Vec<_>>()
            .join(", "),
        serde_json::Value::String(text) => text.clone(),
        _ => String::new(),
    }
}

fn patch_effect_list_field(
    entry: &mut serde_json::Map<String, serde_json::Value>,
    effect_key: &str,
    field: &str,
    trimmed: &str,
) {
    let mut effect = entry
        .get(effect_key)
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    let ids: Vec<serde_json::Value> = trimmed
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| serde_json::Value::String(part.into()))
        .collect();
    if ids.is_empty() {
        effect.remove(field);
    } else {
        effect.insert(field.into(), serde_json::Value::Array(ids));
    }
    if effect.is_empty() {
        entry.remove(effect_key);
    } else {
        entry.insert(effect_key.into(), serde_json::Value::Object(effect));
    }
}

const KIT_EFFECT_SCALAR_KEYS: &[&str] = &[
    "damage",
    "status",
    "status_rounds",
    "sanity",
    "heal",
    "journal",
    "condition",
];
const KIT_EFFECT_EXTRA_KEYS: &[&str] = &["grant", "learn"];

fn patch_effect_field(
    entry: &mut serde_json::Map<String, serde_json::Value>,
    effect_key: &str,
    field: &str,
    trimmed: &str,
) {
    let mut effect = entry
        .get(effect_key)
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    if trimmed.is_empty() {
        effect.remove(field);
    } else if matches!(field, "sanity" | "heal" | "status_rounds") {
        if let Ok(n) = trimmed.parse::<i64>() {
            effect.insert(field.into(), n.into());
        } else {
            effect.insert(field.into(), trimmed.into());
        }
    } else {
        effect.insert(field.into(), trimmed.into());
    }
    if effect.is_empty() {
        entry.remove(effect_key);
    } else {
        entry.insert(effect_key.into(), serde_json::Value::Object(effect));
    }
}

/// Dicebound-quality default faces for each kit kind.
pub fn default_card_face(kind: &str) -> CardFace {
    match kind {
        "enemies" => CardFace {
            id: "enemies".into(),
            kind: "enemies".into(),
            label: "Enemy card".into(),
            w: 260.0,
            h: 380.0,
            slots: vec![
                slot("tier", "Tier", "tier", 0.08, 0.03, 0.4, 0.045),
                slot("title", "Title", "name", 0.08, 0.08, 0.84, 0.07),
                slot("art", "Art", "art", 0.08, 0.16, 0.84, 0.22),
                slot("stats", "Stats", "stats", 0.08, 0.40, 0.84, 0.08),
                slot("resist", "Resist", "resist", 0.08, 0.50, 0.40, 0.08),
                slot("vuln", "Vuln", "vuln", 0.52, 0.50, 0.40, 0.08),
                slot("attacks", "Attacks", "attack_table", 0.08, 0.60, 0.84, 0.16),
                slot("marks", "Marks", "weak_points", 0.08, 0.78, 0.84, 0.12),
                slot("footer", "Id", "id", 0.08, 0.92, 0.4, 0.045),
            ],
        },
        "npcs" => CardFace {
            id: "npcs".into(),
            kind: "npcs".into(),
            label: "NPC card".into(),
            w: 240.0,
            h: 336.0,
            slots: vec![
                slot("title", "Title", "name", 0.08, 0.06, 0.84, 0.08),
                slot("art", "Art", "art", 0.08, 0.16, 0.84, 0.36),
                slot("body", "Personality", "personality", 0.08, 0.56, 0.84, 0.28),
                slot("footer", "Id", "id", 0.08, 0.90, 0.4, 0.05),
            ],
        },
        "tokens" => CardFace {
            id: "tokens".into(),
            kind: "tokens".into(),
            label: "Token card".into(),
            w: 240.0,
            h: 336.0,
            slots: vec![
                slot("kicker", "Type", "type", 0.08, 0.05, 0.5, 0.05),
                slot("title", "Title", "name", 0.08, 0.12, 0.84, 0.08),
                slot("art", "Art", "art", 0.08, 0.22, 0.84, 0.28),
                slot("body", "Effect", "effect", 0.08, 0.54, 0.84, 0.20),
                slot("abilities", "Plays", "plays", 0.08, 0.76, 0.84, 0.12),
            ],
        },
        "puzzles" => CardFace {
            id: "puzzles".into(),
            kind: "puzzles".into(),
            label: "Puzzle card".into(),
            w: 240.0,
            h: 336.0,
            slots: vec![
                slot("title", "Title", "name", 0.08, 0.06, 0.84, 0.08),
                slot("body", "Hint", "hint", 0.08, 0.18, 0.84, 0.28),
                slot("check", "Force", "force_ability", 0.08, 0.50, 0.84, 0.08),
                slot("notes", "Notes", "notes", 0.08, 0.62, 0.84, 0.22),
            ],
        },
        "items" => CardFace {
            id: "items".into(),
            kind: "items".into(),
            label: "Item card".into(),
            w: 240.0,
            h: 336.0,
            slots: vec![
                slot("kicker", "Kind", "kind", 0.08, 0.04, 0.5, 0.05),
                slot("title", "Title", "name", 0.08, 0.10, 0.84, 0.08),
                slot("art", "Art", "art", 0.08, 0.19, 0.84, 0.28),
                slot(
                    "abilities",
                    "Abilities",
                    "abilities",
                    0.08,
                    0.49,
                    0.84,
                    0.22,
                ),
                slot("body", "Notes", "notes", 0.08, 0.72, 0.84, 0.18),
                slot("footer", "Id", "id", 0.08, 0.92, 0.4, 0.04),
            ],
        },
        other => CardFace {
            id: other.into(),
            kind: other.into(),
            label: format!("{} card", other.replace('-', " ")),
            w: 240.0,
            h: 336.0,
            slots: vec![
                slot("title", "Title", "name", 0.08, 0.06, 0.84, 0.08),
                slot("art", "Art", "art", 0.08, 0.16, 0.84, 0.32),
                slot("body", "Summary", "summary", 0.08, 0.50, 0.84, 0.14),
                slot(
                    "abilities",
                    "Abilities",
                    "abilities",
                    0.08,
                    0.66,
                    0.84,
                    0.18,
                ),
                slot("notes", "Notes", "notes", 0.08, 0.86, 0.84, 0.06),
                slot("footer", "Id", "id", 0.08, 0.94, 0.4, 0.04),
            ],
        },
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SheetField {
    pub key: String,
    pub value: String,
    pub long: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Sheet {
    pub id: String,
    pub name: String,
    pub note: String,
    pub fields: Vec<SheetField>,
    /// The character's authored dice, kept apart from a test roll.
    #[serde(default)]
    pub dice: serde_json::Value,
}

/// Shop attribution kept as separate roles so the shelf can filter by pill later.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Credits {
    #[serde(default)]
    pub designer: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub publisher: String,
    #[serde(default)]
    pub developer: String,
}

impl Credits {
    /// Dicebound / Bell's Red Requiem — designed by Justin French & James Buckle.
    pub fn dicebound() -> Self {
        Self {
            designer: "Justin French & James Buckle".into(),
            author: "Justin French & James Buckle".into(),
            developer: "Enedi".into(),
            publisher: String::new(),
        }
    }

    /// Other Enedi-authored work (not Dicebound). Do not use for mapped systems.
    pub fn enedi() -> Self {
        Self {
            designer: "Enedi".into(),
            author: "Enedi".into(),
            developer: "Enedi".into(),
            publisher: String::new(),
        }
    }

    /// Engine mapping / packaging only — never claims designer or author.
    pub fn developed_by_enedi() -> Self {
        Self {
            developer: "Enedi".into(),
            ..Default::default()
        }
    }

    /// Fork of catalog content: keep designer/publisher; author/developer from the account.
    pub fn from_fork(source: &Credits, account_name: &str) -> Self {
        let me = account_name.trim();
        let mut next = Self {
            designer: source.designer.clone(),
            publisher: source.publisher.clone(),
            author: String::new(),
            developer: String::new(),
        };
        if !me.is_empty() {
            next.author = me.to_string();
            next.developer = me.to_string();
        } else if !source.author.trim().is_empty() {
            next.author = source.author.clone();
            next.developer = if source.developer.trim().is_empty() {
                source.author.clone()
            } else {
                source.developer.clone()
            };
        }
        next
    }

    /// New blank work owned by this account (designer left for the author to set).
    pub fn owned_by(account_name: &str) -> Self {
        let me = account_name.trim();
        if me.is_empty() {
            return Self::default();
        }
        Self {
            author: me.to_string(),
            developer: me.to_string(),
            ..Default::default()
        }
    }

    pub fn is_empty(&self) -> bool {
        self.designer.trim().is_empty()
            && self.author.trim().is_empty()
            && self.publisher.trim().is_empty()
            && self.developer.trim().is_empty()
    }

    /// Stable role order for shop pills / future filters.
    pub fn roles(&self) -> Vec<(&'static str, &str)> {
        let mut rows = Vec::new();
        for (role, value) in [
            ("Designer", self.designer.as_str()),
            ("Author", self.author.as_str()),
            ("Publisher", self.publisher.as_str()),
            ("Developer", self.developer.as_str()),
        ] {
            let value = value.trim();
            if !value.is_empty() {
                rows.push((role, value));
            }
        }
        rows
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Scenario {
    pub id: String,
    pub title: String,
    pub ruleset: String,
    /// Basename under `engine/scenarios`, when this scenario is a file.
    pub file: String,
    #[serde(skip)]
    pub source_yaml: String,
    pub description: String,
    pub setup: String,
    pub voice: String,
    /// Shop attribution roles (designer / author / publisher / developer).
    #[serde(default)]
    pub credit: Credits,
    /// Catalog / shipped scenario — read-only until the user makes a copy.
    #[serde(default)]
    pub built_in: bool,
    /// Picture from the asset library, stored as `scenario.yaml|image.jpg`.
    pub art: String,
    pub starting: String,
    /// Climax or finale place marked on the map. Empty until set.
    #[serde(default)]
    pub ending: String,
    pub places: Vec<Place>,
    pub people: Vec<Person>,
    pub items: Vec<Item>,
    pub facts: Vec<Fact>,
    pub aims: Vec<Aim>,
    pub threats: Vec<Threat>,
    pub sheets: Vec<Sheet>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Entry {
    pub id: String,
    pub kind: String,
    #[serde(default)]
    pub title: String,
    pub text: String,
    /// The engine already runs this entry. The studio does not let an author claim that.
    pub runs: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(flatten)]
    pub details: EntryFields,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Chapter {
    pub id: String,
    pub title: String,
    pub about: String,
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub required: bool,
    /// Who this chapter is written for. Empty means players and the GM.
    #[serde(default)]
    pub audience: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ScreenBlock {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct ScreenZone {
    pub id: String,
    pub title: String,
    pub blocks: Vec<ScreenBlock>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RailTab {
    pub id: String,
    pub label: String,
    /// Optional library icon as `library.yaml|file.png`. Empty uses the built-in rail mark.
    #[serde(default)]
    pub icon: String,
}

/// The player RHSP and the GM desk for one ruleset. The live table reads this arrangement.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Screens {
    #[serde(default)]
    pub rail: Vec<RailTab>,
    #[serde(default)]
    pub player: Vec<ScreenZone>,
    #[serde(default)]
    pub gm: Vec<ScreenZone>,
}

impl Screens {
    pub fn zones(&self, face: DeskFace) -> &[ScreenZone] {
        match face {
            DeskFace::Player => &self.player,
            DeskFace::Gm => &self.gm,
        }
    }

    fn zones_mut(&mut self, face: DeskFace) -> &mut Vec<ScreenZone> {
        match face {
            DeskFace::Player => &mut self.player,
            DeskFace::Gm => &mut self.gm,
        }
    }
}

impl DeskFace {
    pub fn screen_id(self) -> &'static str {
        match self {
            Self::Player => "player",
            Self::Gm => "gm",
        }
    }
}

/// An insertion boundary in the destination's order *before* removing the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenInsertion {
    pub zone: String,
    pub index: usize,
}

pub struct ScreenDesigner {
    pub face: DeskFace,
    pub tab: String,
    pub hover: Option<ScreenInsertion>,
    pub dragging: Option<String>,
    undo: HashMap<String, Vec<(DeskFace, Vec<ScreenZone>)>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ScreenComponent {
    pub id: String,
    pub title: String,
    pub group: String,
    pub faces: std::collections::BTreeMap<String, ScreenComponentPlacement>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ScreenComponentPlacement {
    pub zones: Vec<String>,
}

impl Default for ScreenDesigner {
    fn default() -> Self {
        Self {
            face: DeskFace::Player,
            tab: "play".into(),
            hover: None,
            dragging: None,
            undo: HashMap::new(),
        }
    }
}

impl ScreenDesigner {
    fn enter_book(&mut self) {
        self.face = DeskFace::Player;
        self.tab = "play".into();
        self.hover = None;
        self.dragging = None;
    }

    pub fn can_undo(&self, book: &str) -> bool {
        self.undo
            .get(book)
            .is_some_and(|history| !history.is_empty())
    }
}

/// An author's sentence on a generated section. It is not a rule.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct BookNote {
    pub id: String,
    pub text: String,
    /// The rule this sentence was written against. A later change marks the sentence stale.
    #[serde(default)]
    pub rule: String,
}

/// One generated book section and the entity it was read from.
pub struct ReadingSection {
    pub id: String,
    pub title: String,
    pub generated: String,
    pub owner: String,
    pub kind: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Book {
    pub id: String,
    pub name: String,
    pub family: String,
    pub says: String,
    /// Cover as `owner.yaml|file.jpg`. Empty keeps the built-in plate when one exists.
    #[serde(default)]
    pub art: String,
    /// Shop attribution roles (designer / author / publisher / developer).
    #[serde(default)]
    pub credit: Credits,
    pub runs: bool,
    #[serde(default)]
    pub built_in: bool,
    pub chapters: Vec<Chapter>,
    #[serde(default)]
    pub screens: Screens,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub component_catalog: Vec<ScreenComponent>,
    #[serde(default)]
    pub revision: String,
    #[serde(default)]
    pub flags: std::collections::BTreeMap<String, bool>,
    #[serde(default)]
    pub mechanics: std::collections::BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub wait_lines: std::collections::BTreeMap<String, String>,
    /// True once an author has renamed, rewritten, or reordered these groups.
    /// False keeps the sheet's guide and does not freeze it into the save.
    #[serde(default)]
    pub ruling_custom: bool,
    /// How engine values are grouped on the page. The sheet catalog until customized.
    #[serde(default)]
    pub ruling_sections: Vec<RulingSection>,
    // Keep an unfamiliar kernel intact on the wire. The Engine editor opens
    // only the version and host it can edit without losing fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kernels: Option<serde_json::Value>,
    #[serde(default)]
    pub runtime_status: String,
    /// Reusable Items / NPCs / Enemies / Puzzles / Tokens for this ruleset.
    #[serde(default)]
    pub kit: RulesKit,
    /// World catalog: climates, surfaces, trigger kinds, clock types, ops.
    #[serde(default)]
    pub world: serde_json::Value,
    /// Premade characters this ruleset adds (builder drafts, rules-checked on save).
    #[serde(default)]
    pub characters: Vec<serde_json::Value>,
    /// The catalog ruleset this one was copied from; its first save starts from it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub forked_from: String,
    /// The character sheet (`schema`) and the premades the catalog ships (`shipped`).
    #[serde(default, skip_serializing)]
    pub character_library: serde_json::Value,
    /// Fields, tracks, a creation budget, and a loadout. The compiler reads this.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub character: serde_json::Value,
    /// Where the procedure document came from: authored, book, generated, or none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub procedures_origin: String,
    /// Revision of that document. Empty when nothing is stored.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub procedures_revision: String,
    /// What the next save does with the document: keep, replace, or clear.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub procedures_intent: String,
    /// Advice beside a generated section. The compiler never reads it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub advice: Vec<BookNote>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct RulingSection {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub sentence: String,
    #[serde(default)]
    pub fields: Vec<RulingField>,
    /// False when the value is stored for authors but not applied by the runtime yet.
    #[serde(default = "ruling_runs_default")]
    pub runs: bool,
}

fn ruling_runs_default() -> bool {
    true
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct RulingField {
    pub key: String,
    pub label: String,
    #[serde(default)]
    pub kind: String,
}

#[derive(Default, Deserialize)]
pub struct KernelCatalog {
    pub version: i64,
    pub hosts: Vec<String>,
    pub targets: Vec<String>,
    pub effects: Vec<String>,
    #[serde(default)]
    pub track_kinds: Vec<String>,
    #[serde(default)]
    pub icons: Vec<String>,
    #[serde(default)]
    pub protocols: BTreeMap<String, ProtocolVocabulary>,
    pub templates: BTreeMap<String, serde_json::Value>,
}

#[derive(Deserialize)]
pub struct ProtocolVocabulary {
    pub moves: Vec<String>,
    pub resource: String,
    pub roles: Vec<String>,
    pub discount_moves: Vec<String>,
    pub win: Vec<String>,
    pub lose: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelSpec {
    pub version: i64,
    pub host: String,
    pub resources: Vec<KernelResource>,
    pub actions: Vec<KernelAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracks: Option<Vec<KernelTrack>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_struggle: Option<KernelStruggle>,
}

impl KernelSpec {
    pub const HOST: &'static str = "pool_spend_roll";
    pub const CARD_TEMPLATE: &'static str = "card_struggle";
    pub const VERSION: i64 = 1;

    fn supported(&self, catalog: &KernelCatalog) -> bool {
        self.version == Self::VERSION
            && self.version == catalog.version
            && self.host == Self::HOST
            && catalog.hosts.contains(&self.host)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
pub enum EngineSpec {
    Pool(KernelSpec),
    Quorum(QuorumKernel),
}

impl EngineSpec {
    pub const QUORUM: &'static str = "quorum_v1";

    fn supported(&self, catalog: &KernelCatalog) -> bool {
        match self {
            Self::Pool(spec) => spec.supported(catalog),
            Self::Quorum(spec) => {
                spec.version == KernelSpec::VERSION
                    && spec.version == catalog.version
                    && spec.host == Self::QUORUM
                    && spec.protocol.id == Self::QUORUM
                    && catalog.hosts.contains(&spec.host)
                    && catalog
                        .protocols
                        .get(Self::QUORUM)
                        .is_some_and(|vocabulary| {
                            let protocol = &spec.protocol;
                            vocabulary.resource == "Attention"
                                && vocabulary
                                    .win
                                    .iter()
                                    .map(String::as_str)
                                    .collect::<HashSet<_>>()
                                    == HashSet::from(["min_seals", "max_open_challenges"])
                                && vocabulary
                                    .lose
                                    .iter()
                                    .map(String::as_str)
                                    .collect::<HashSet<_>>()
                                    == HashSet::from(["ticks_lte", "drift_gte"])
                                && !vocabulary.roles.is_empty()
                                && protocol.moves.len() == vocabulary.moves.len()
                                && quorum_moves_supported(&protocol.moves, vocabulary)
                        })
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct QuorumKernel {
    version: i64,
    host: String,
    protocol: QuorumProtocol,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct QuorumProtocol {
    id: String,
    moves: Vec<QuorumMove>,
    win: QuorumWin,
    lose: QuorumLose,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct QuorumMove {
    id: String,
    cost: QuorumCost,
    #[serde(
        default,
        deserialize_with = "present_discounts",
        skip_serializing_if = "Option::is_none"
    )]
    discounts: Option<BTreeMap<String, i64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    op: Option<String>,
}

const FRAME_OPS: [&str; 7] = [
    "insert_warrant",
    "open_challenge",
    "add_cites",
    "amend_warrant",
    "reveal_fact",
    "seal_frame",
    "wait",
];
const DISCOUNT_OPS: [&str; 2] = ["insert_warrant", "open_challenge"];

fn quorum_move_key(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

fn quorum_moves_supported(moves: &[QuorumMove], vocabulary: &ProtocolVocabulary) -> bool {
    let authored = moves.iter().any(|row| row.op.is_some());
    let ids_ok = if authored {
        moves
            .iter()
            .all(|row| row.op.is_some() && quorum_move_key(&row.id))
            && moves
                .iter()
                .map(|row| row.id.as_str())
                .collect::<HashSet<_>>()
                .len()
                == moves.len()
            && {
                let ops: HashSet<_> = moves.iter().filter_map(|row| row.op.as_deref()).collect();
                ops.len() == FRAME_OPS.len() && FRAME_OPS.iter().all(|op| ops.contains(op))
            }
    } else {
        vocabulary
            .moves
            .iter()
            .all(|id| moves.iter().filter(|row| row.id == *id).count() == 1)
    };
    ids_ok
        && moves.iter().all(|row| {
            row.discounts.as_ref().is_none_or(|discounts| {
                let allowed = match row.op.as_deref() {
                    Some(op) => DISCOUNT_OPS.contains(&op),
                    None => vocabulary.discount_moves.contains(&row.id),
                };
                allowed && discounts.keys().all(|role| vocabulary.roles.contains(role))
            })
        })
}

fn present_discounts<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<BTreeMap<String, i64>>, D::Error> {
    BTreeMap::deserialize(deserializer).map(Some)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct QuorumCost {
    #[serde(rename = "Attention")]
    attention: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged)]
enum QuorumSeals {
    Count(i64),
    All(QuorumAll),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum QuorumAll {
    All,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct QuorumWin {
    min_seals: QuorumSeals,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    max_open_challenges: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct QuorumLose {
    ticks_lte: i64,
    drift_gte: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelResource {
    pub id: String,
    pub label: String,
    pub initial: i64,
    pub maximum: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelTrack {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub initial: i64,
    pub maximum: i64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelAction {
    pub id: String,
    pub label: String,
    pub target: String,
    pub cost: BTreeMap<String, i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit: Option<KernelEffect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roll: Option<KernelRoll>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub miss: Option<KernelEffect>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum KernelRoll {
    Threshold {
        sides: i64,
        threshold: i64,
    },
    Table {
        sides: i64,
        outcomes: Vec<KernelBand>,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelBand {
    pub id: String,
    pub label: String,
    pub min: i64,
    pub max: i64,
    pub effect: KernelEffect,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelStruggle {
    pub icons: Vec<String>,
    pub hand: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opposition_hand: Option<Vec<String>>,
    pub cards: Vec<KernelCard>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelCard {
    pub id: String,
    pub label: String,
    pub icons: BTreeMap<String, i64>,
    pub plays: Vec<KernelPlay>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KernelPlay {
    pub id: String,
    pub label: String,
    pub icon: String,
    pub icon_cost: i64,
    pub cost: BTreeMap<String, i64>,
    pub win: KernelEffect,
    pub tie: KernelEffect,
    pub loss: KernelEffect,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum KernelEffect {
    None,
    Adjust { resource: String, amount: i64 },
    AdjustTrack { track: String, amount: i64 },
}

#[derive(Deserialize)]
pub struct KernelPreview {
    pub target: String,
    pub roll: Option<i64>,
    pub hit: Option<bool>,
    pub outcome: Option<KernelOutcome>,
    pub struggle: Option<KernelContest>,
    pub before: BTreeMap<String, BTreeMap<String, i64>>,
    pub balances: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default)]
    pub before_tracks: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default)]
    pub tracks: BTreeMap<String, BTreeMap<String, i64>>,
    #[serde(default)]
    pub before_hands: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub hands: BTreeMap<String, Vec<String>>,
}

#[derive(Deserialize)]
pub struct KernelOutcome {
    pub label: String,
}

#[derive(Deserialize)]
pub struct KernelContest {
    pub card: String,
    pub icon: String,
    pub icon_cost: i64,
    pub strength: i64,
    pub opposition: i64,
}

#[derive(Deserialize)]
pub struct QuorumPreview {
    pub before: QuorumSnapshot,
    pub after: QuorumSnapshot,
    pub blocked: Option<String>,
}

#[derive(Deserialize)]
pub struct QuorumSnapshot {
    pub attention: i64,
    pub ticks: i64,
    pub drift: i64,
    pub seals: i64,
    pub open_challenges: i64,
    pub status: String,
}

pub struct DraftResource {
    pub id: String,
    pub label: TextEdit,
    pub initial: NumberFieldState,
    pub maximum: NumberFieldState,
}

pub struct DraftTrack {
    pub limit: DraftResource,
    pub kind: String,
}

pub struct DraftAction {
    pub id: String,
    pub label: TextEdit,
    pub target: String,
    pub costs: BTreeMap<String, NumberFieldState>,
    pub roll: Option<DraftRoll>,
    pub hit: DraftEffect,
    pub miss: Option<DraftEffect>,
}

pub struct DraftRoll {
    pub sides: NumberFieldState,
    pub threshold: NumberFieldState,
    pub outcomes: Option<Vec<DraftBand>>,
}

pub struct DraftBand {
    pub id: String,
    pub label: TextEdit,
    pub min: NumberFieldState,
    pub max: NumberFieldState,
    pub effect: DraftEffect,
}

pub struct DraftStruggle {
    pub icons: Vec<String>,
    pub hand: Vec<String>,
    pub opposition_hand: Option<Vec<String>>,
    pub cards: Vec<DraftCard>,
}

pub struct DraftCard {
    pub id: String,
    pub label: TextEdit,
    pub icons: BTreeMap<String, NumberFieldState>,
    pub plays: Vec<DraftPlay>,
}

pub struct DraftPlay {
    pub id: String,
    pub label: TextEdit,
    pub icon: String,
    pub icon_cost: NumberFieldState,
    pub costs: BTreeMap<String, NumberFieldState>,
    pub effects: [DraftEffect; 3],
}

pub enum DraftEffect {
    None,
    Adjust {
        resource: String,
        amount: NumberFieldState,
    },
    AdjustTrack {
        track: String,
        amount: NumberFieldState,
    },
}

pub struct DraftQuorumMove {
    pub id: String,
    pub id_edit: TextEdit,
    pub attention: NumberFieldState,
    pub discounts: Option<BTreeMap<String, NumberFieldState>>,
    pub op: Option<String>,
}

const LEGACY_MOVE_OPS: [(&str, &str); 7] = [
    ("cite", "add_cites"),
    ("challenge", "open_challenge"),
    ("revise", "amend_warrant"),
    ("propose", "insert_warrant"),
    ("retrieve", "reveal_fact"),
    ("seal", "seal_frame"),
    ("pass", "wait"),
];

pub struct DraftQuorum {
    pub moves: Vec<DraftQuorumMove>,
    pub min_seals: Option<NumberFieldState>,
    pub max_open_challenges: Option<NumberFieldState>,
    pub ticks_lte: NumberFieldState,
    pub drift_gte: NumberFieldState,
    pub sample_role: String,
    pub preview: Option<QuorumPreview>,
}

impl DraftQuorum {
    fn new(protocol: QuorumProtocol) -> Self {
        Self {
            moves: protocol
                .moves
                .into_iter()
                .map(|row| DraftQuorumMove {
                    id_edit: TextEdit::new(&row.id),
                    id: row.id,
                    attention: quorum_number_edit(row.cost.attention),
                    discounts: row.discounts.map(|values| {
                        values
                            .into_iter()
                            .map(|(role, value)| (role, quorum_number_edit(value)))
                            .collect()
                    }),
                    op: row.op,
                })
                .collect(),
            min_seals: match protocol.win.min_seals {
                QuorumSeals::Count(count) => Some(quorum_number_edit(count)),
                QuorumSeals::All(_) => None,
            },
            max_open_challenges: protocol.win.max_open_challenges.map(quorum_number_edit),
            ticks_lte: quorum_number_edit(protocol.lose.ticks_lte),
            drift_gte: quorum_number_edit(protocol.lose.drift_gte),
            sample_role: "composer".into(),
            preview: None,
        }
    }

    fn bind_ops(&mut self) {
        if self.moves.iter().all(|row| row.op.is_some()) {
            return;
        }
        for row in &mut self.moves {
            if row.op.is_none() {
                row.op = LEGACY_MOVE_OPS
                    .iter()
                    .find(|(id, _)| *id == row.id)
                    .map(|(_, op)| (*op).to_string());
            }
        }
    }

    pub fn rename_move(&mut self, index: usize, action: &mut String) -> Result<(), String> {
        let Some(row) = self.moves.get(index) else {
            return Ok(());
        };
        let previous = row.id.clone();
        let typed = row.id_edit.text.trim().to_ascii_lowercase();
        if typed == self.moves[index].id {
            return Ok(());
        }
        if !quorum_move_key(&typed) {
            return Err("A move name must be a short lowercase key such as lodge.".into());
        }
        if self
            .moves
            .iter()
            .enumerate()
            .any(|(other, row)| other != index && row.id == typed)
        {
            return Err("Each move needs its own name.".into());
        }
        self.bind_ops();
        if self.moves[index].op.is_none() {
            return Err("This move has no Frame operation to keep after a rename.".into());
        }
        self.moves[index].id = typed.clone();
        if *action == previous {
            *action = typed;
        }
        Ok(())
    }

    fn spec(&self) -> Result<QuorumKernel, String> {
        let moves = self
            .moves
            .iter()
            .map(|row| {
                let typed = row.id_edit.text.trim().to_ascii_lowercase();
                if typed != row.id {
                    return Err(format!(
                        "{} is not a usable move name.",
                        row.id_edit.text.trim()
                    ));
                }
                let discounts = row
                    .discounts
                    .as_ref()
                    .map(|discounts| {
                        discounts
                            .iter()
                            .map(|(role, amount)| {
                                Ok((
                                    role.clone(),
                                    engine_number(amount, &format!("{} {role} discount", row.id))?,
                                ))
                            })
                            .collect::<Result<BTreeMap<_, _>, String>>()
                    })
                    .transpose()?;
                Ok(QuorumMove {
                    id: row.id.clone(),
                    cost: QuorumCost {
                        attention: engine_number(
                            &row.attention,
                            &format!("{} Attention cost", row.id),
                        )?,
                    },
                    discounts,
                    op: row.op.clone(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(QuorumKernel {
            version: KernelSpec::VERSION,
            host: EngineSpec::QUORUM.into(),
            protocol: QuorumProtocol {
                id: EngineSpec::QUORUM.into(),
                moves,
                win: QuorumWin {
                    min_seals: match &self.min_seals {
                        Some(count) => QuorumSeals::Count(engine_number(count, "Minimum seals")?),
                        None => QuorumSeals::All(QuorumAll::All),
                    },
                    max_open_challenges: self
                        .max_open_challenges
                        .as_ref()
                        .map(|count| engine_number(count, "Maximum open challenges"))
                        .transpose()?,
                },
                lose: QuorumLose {
                    ticks_lte: engine_number(&self.ticks_lte, "Ticks threshold")?,
                    drift_gte: engine_number(&self.drift_gte, "Drift threshold")?,
                },
            },
        })
    }
}

pub struct EngineDraft {
    saved: Option<EngineSpec>,
    pub resources: Vec<DraftResource>,
    pub actions: Vec<DraftAction>,
    pub tracks: Vec<DraftTrack>,
    pub struggle: Option<DraftStruggle>,
    pub quorum: Option<DraftQuorum>,
    pub action: String,
    pub face: NumberFieldState,
    pub preview: Option<KernelPreview>,
    pub note: String,
}

pub(super) fn number_edit(value: i64) -> NumberFieldState {
    NumberFieldState::new(Some(value as f64))
}

fn quorum_number_edit(value: i64) -> NumberFieldState {
    // Keep exact wire integers on load; the spinner itself uses f64.
    let mut field = NumberFieldState::empty();
    field.set_value_formatted(Some(value as f64), value.to_string());
    field
}

fn engine_number(edit: &NumberFieldState, label: &str) -> Result<i64, String> {
    edit.text()
        .trim()
        .parse()
        .map_err(|_| format!("{label}: enter a whole number."))
}

impl From<&KernelEffect> for DraftEffect {
    fn from(effect: &KernelEffect) -> Self {
        match effect {
            KernelEffect::None => Self::None,
            KernelEffect::Adjust { resource, amount } => Self::Adjust {
                resource: resource.clone(),
                amount: number_edit(*amount),
            },
            KernelEffect::AdjustTrack { track, amount } => Self::AdjustTrack {
                track: track.clone(),
                amount: number_edit(*amount),
            },
        }
    }
}

impl DraftEffect {
    pub fn adjust(resource: String) -> Self {
        Self::Adjust {
            resource,
            amount: number_edit(1),
        }
    }

    pub fn adjust_track(track: String) -> Self {
        Self::AdjustTrack {
            track,
            amount: number_edit(1),
        }
    }

    fn spec(&self, label: &str) -> Result<KernelEffect, String> {
        Ok(match self {
            Self::None => KernelEffect::None,
            Self::Adjust { resource, amount } => KernelEffect::Adjust {
                resource: resource.clone(),
                amount: engine_number(amount, label)?,
            },
            Self::AdjustTrack { track, amount } => KernelEffect::AdjustTrack {
                track: track.clone(),
                amount: engine_number(amount, label)?,
            },
        })
    }

    fn uses(&self, id: &str, track: bool) -> bool {
        match self {
            Self::Adjust { resource, .. } => !track && resource == id,
            Self::AdjustTrack { track: key, .. } => track && key == id,
            Self::None => false,
        }
    }
}

impl Default for DraftRoll {
    fn default() -> Self {
        Self {
            sides: number_edit(20),
            threshold: number_edit(10),
            outcomes: None,
        }
    }
}

fn draft_amounts(values: &BTreeMap<String, i64>) -> BTreeMap<String, NumberFieldState> {
    values
        .iter()
        .map(|(id, amount)| (id.clone(), number_edit(*amount)))
        .collect()
}

fn kernel_amounts(
    values: &BTreeMap<String, NumberFieldState>,
    context: &str,
) -> Result<BTreeMap<String, i64>, String> {
    let mut result = BTreeMap::new();
    for (id, edit) in values {
        let amount = engine_number(edit, &format!("{context} · {id}"))?;
        if amount != 0 {
            result.insert(id.clone(), amount);
        }
    }
    Ok(result)
}

impl DraftRoll {
    fn new(roll: &KernelRoll) -> Self {
        match roll {
            KernelRoll::Threshold { sides, threshold } => Self {
                sides: number_edit(*sides),
                threshold: number_edit(*threshold),
                outcomes: None,
            },
            KernelRoll::Table { sides, outcomes } => Self {
                sides: number_edit(*sides),
                threshold: number_edit(1),
                outcomes: Some(
                    outcomes
                        .iter()
                        .map(|row| DraftBand {
                            id: row.id.clone(),
                            label: TextEdit::new(&row.label),
                            min: number_edit(row.min),
                            max: number_edit(row.max),
                            effect: (&row.effect).into(),
                        })
                        .collect(),
                ),
            },
        }
    }

    fn spec(&self, id: &str) -> Result<KernelRoll, String> {
        let sides = engine_number(&self.sides, &format!("{id} die sides"))?;
        if let Some(bands) = &self.outcomes {
            let outcomes = bands
                .iter()
                .map(|row| {
                    let context = format!("{id} · {}", row.id);
                    Ok(KernelBand {
                        id: row.id.clone(),
                        label: row.label.text.clone(),
                        min: engine_number(&row.min, &format!("{context} first face"))?,
                        max: engine_number(&row.max, &format!("{context} last face"))?,
                        effect: row.effect.spec(&format!("{context} adjustment"))?,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            Ok(KernelRoll::Table { sides, outcomes })
        } else {
            Ok(KernelRoll::Threshold {
                sides,
                threshold: engine_number(&self.threshold, &format!("{id} hit threshold"))?,
            })
        }
    }

    fn add_band(&mut self, min: i64, max: i64) {
        let Some(rows) = &mut self.outcomes else {
            return;
        };
        if rows.len() >= 32 {
            return;
        }
        let id = (1..)
            .map(|n| format!("outcome_{n}"))
            .find(|id| rows.iter().all(|row| row.id != *id))
            .unwrap();
        rows.push(DraftBand {
            id,
            label: TextEdit::new("New outcome"),
            min: number_edit(min),
            max: number_edit(max),
            effect: DraftEffect::None,
        });
    }
}

impl DraftStruggle {
    fn new(wire: &KernelStruggle) -> Self {
        Self {
            icons: wire.icons.clone(),
            hand: wire.hand.clone(),
            opposition_hand: wire.opposition_hand.clone(),
            cards: wire
                .cards
                .iter()
                .map(|card| DraftCard {
                    id: card.id.clone(),
                    label: TextEdit::new(&card.label),
                    icons: draft_amounts(&card.icons),
                    plays: card
                        .plays
                        .iter()
                        .map(|play| DraftPlay {
                            id: play.id.clone(),
                            label: TextEdit::new(&play.label),
                            icon: play.icon.clone(),
                            icon_cost: number_edit(play.icon_cost),
                            costs: draft_amounts(&play.cost),
                            effects: [&play.win, &play.tie, &play.loss].map(DraftEffect::from),
                        })
                        .collect(),
                })
                .collect(),
        }
    }

    fn spec(&self) -> Result<KernelStruggle, String> {
        let cards = self
            .cards
            .iter()
            .map(|card| {
                let plays = card
                    .plays
                    .iter()
                    .map(|play| {
                        let effect = |i: usize, branch: &str| {
                            play.effects[i].spec(&format!("{} {branch} adjustment", play.id))
                        };
                        Ok(KernelPlay {
                            id: play.id.clone(),
                            label: play.label.text.clone(),
                            icon: play.icon.clone(),
                            icon_cost: engine_number(
                                &play.icon_cost,
                                &format!("{} icons committed", play.id),
                            )?,
                            cost: kernel_amounts(&play.costs, &format!("{} cost", play.id))?,
                            win: effect(0, "win")?,
                            tie: effect(1, "tie")?,
                            loss: effect(2, "loss")?,
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                Ok(KernelCard {
                    id: card.id.clone(),
                    label: card.label.text.clone(),
                    icons: kernel_amounts(&card.icons, &format!("{} icon count", card.id))?,
                    plays,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(KernelStruggle {
            icons: self.icons.clone(),
            hand: self.hand.clone(),
            opposition_hand: self.opposition_hand.clone(),
            cards,
        })
    }
}

impl EngineDraft {
    fn new(spec: EngineSpec, saved: bool) -> Self {
        let baseline = saved.then(|| spec.clone());
        let spec = match spec {
            EngineSpec::Pool(spec) => spec,
            EngineSpec::Quorum(spec) => {
                let quorum = DraftQuorum::new(spec.protocol);
                return Self {
                    saved: baseline,
                    action: quorum
                        .moves
                        .first()
                        .map(|row| row.id.clone())
                        .unwrap_or_default(),
                    quorum: Some(quorum),
                    resources: Vec::new(),
                    actions: Vec::new(),
                    tracks: Vec::new(),
                    struggle: None,
                    face: number_edit(1),
                    preview: None,
                    note: String::new(),
                };
            }
        };
        let resources = spec
            .resources
            .iter()
            .map(|row| DraftResource {
                id: row.id.clone(),
                label: TextEdit::new(&row.label),
                initial: number_edit(row.initial),
                maximum: number_edit(row.maximum),
            })
            .collect();
        let actions = spec
            .actions
            .iter()
            .map(|row| DraftAction {
                id: row.id.clone(),
                label: TextEdit::new(&row.label),
                target: row.target.clone(),
                costs: draft_amounts(&row.cost),
                roll: row.roll.as_ref().map(DraftRoll::new),
                hit: row
                    .hit
                    .as_ref()
                    .map_or(DraftEffect::None, DraftEffect::from),
                miss: row.miss.as_ref().map(DraftEffect::from),
            })
            .collect();
        Self {
            resources,
            actions,
            tracks: spec
                .tracks
                .iter()
                .flatten()
                .map(|row| DraftTrack {
                    kind: row.kind.clone(),
                    limit: DraftResource {
                        id: row.id.clone(),
                        label: TextEdit::new(&row.label),
                        initial: number_edit(row.initial),
                        maximum: number_edit(row.maximum),
                    },
                })
                .collect(),
            struggle: spec.card_struggle.as_ref().map(DraftStruggle::new),
            quorum: None,
            action: spec
                .actions
                .first()
                .map(|row| row.id.clone())
                .or_else(|| {
                    spec.card_struggle
                        .iter()
                        .flat_map(|s| &s.cards)
                        .flat_map(|c| &c.plays)
                        .next()
                        .map(|p| p.id.clone())
                })
                .unwrap_or_default(),
            saved: baseline,
            face: number_edit(1),
            preview: None,
            note: String::new(),
        }
    }

    fn spec(&self) -> Result<EngineSpec, String> {
        if let Some(quorum) = &self.quorum {
            return quorum.spec().map(EngineSpec::Quorum);
        }
        let mut resources = Vec::new();
        for row in &self.resources {
            resources.push(KernelResource {
                id: row.id.clone(),
                label: row.label.text.clone(),
                initial: engine_number(&row.initial, &format!("{} starting amount", row.id))?,
                maximum: engine_number(&row.maximum, &format!("{} maximum", row.id))?,
            });
        }
        let mut actions = Vec::new();
        for row in &self.actions {
            let roll = row
                .roll
                .as_ref()
                .map(|roll| roll.spec(&row.id))
                .transpose()?;
            let table = matches!(roll, Some(KernelRoll::Table { .. }));
            actions.push(KernelAction {
                id: row.id.clone(),
                label: row.label.text.clone(),
                target: row.target.clone(),
                cost: kernel_amounts(&row.costs, &format!("{} cost", row.id))?,
                hit: (!table)
                    .then(|| row.hit.spec(&format!("{} hit adjustment", row.id)))
                    .transpose()?,
                miss: if table || roll.is_none() {
                    None
                } else {
                    row.miss
                        .as_ref()
                        .map(|effect| effect.spec(&format!("{} miss adjustment", row.id)))
                        .transpose()?
                },
                roll,
            });
        }
        let tracks = self
            .tracks
            .iter()
            .map(|row| {
                let limit = &row.limit;
                Ok(KernelTrack {
                    id: limit.id.clone(),
                    label: limit.label.text.clone(),
                    kind: row.kind.clone(),
                    initial: engine_number(
                        &limit.initial,
                        &format!("{} starting amount", limit.id),
                    )?,
                    maximum: engine_number(&limit.maximum, &format!("{} maximum", limit.id))?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(EngineSpec::Pool(KernelSpec {
            version: KernelSpec::VERSION,
            host: KernelSpec::HOST.into(),
            resources,
            actions,
            tracks: (!tracks.is_empty()).then_some(tracks),
            card_struggle: self
                .struggle
                .as_ref()
                .map(DraftStruggle::spec)
                .transpose()?,
        }))
    }

    pub fn dirty(&self) -> bool {
        match self.spec() {
            Ok(spec) => self.saved.as_ref() != Some(&spec),
            Err(_) => true,
        }
    }

    pub fn changed(&mut self) {
        self.preview = None;
        if let Some(quorum) = &mut self.quorum {
            quorum.preview = None;
        }
        self.note.clear();
    }

    pub fn select(&mut self, id: &str) {
        self.action = id.into();
        self.face = number_edit(1);
        self.changed();
    }

    pub fn add_resource(&mut self) {
        if self.resources.len() >= 32 {
            return;
        }
        let id = (1..)
            .map(|n| format!("resource_{n}"))
            .find(|id| self.resources.iter().all(|row| row.id != *id))
            .unwrap();
        self.resources.push(DraftResource {
            id,
            label: TextEdit::new("New resource"),
            initial: number_edit(1),
            maximum: number_edit(1),
        });
        self.changed();
    }

    pub fn remove_resource(&mut self, index: usize) {
        if self.struggle.is_none() && self.resources.len() <= 1 {
            return;
        }
        let id = self.resources[index].id.clone();
        if let Some(used) = self.used_limit(&id, false) {
            self.note = format!("{used} uses {id}. Clear that cost or effect before removing it.");
            return;
        }
        for row in &mut self.actions {
            row.costs.remove(&id);
        }
        for play in self
            .struggle
            .iter_mut()
            .flat_map(|s| &mut s.cards)
            .flat_map(|c| &mut c.plays)
        {
            play.costs.remove(&id);
        }
        self.resources.remove(index);
        self.changed();
    }

    pub fn add_action(&mut self) {
        if self.actions.len() >= 32 {
            return;
        }
        let id = self.next_action_id("action");
        self.actions.push(DraftAction {
            id: id.clone(),
            label: TextEdit::new("New action"),
            target: "self".into(),
            costs: BTreeMap::new(),
            roll: None,
            hit: DraftEffect::None,
            miss: None,
        });
        self.select(&id);
    }

    pub fn remove_action(&mut self, index: usize) {
        if self.actions.len() <= 1 && (self.struggle.is_none() || self.action_count() <= 1) {
            return;
        }
        let removed = self.actions.remove(index);
        if self.action == removed.id {
            self.select_fallback();
        }
        self.changed();
    }

    fn plays(&self) -> impl Iterator<Item = &DraftPlay> {
        self.struggle
            .iter()
            .flat_map(|s| &s.cards)
            .flat_map(|c| &c.plays)
    }

    pub fn action_count(&self) -> usize {
        self.actions.len() + self.plays().count()
    }

    fn next_action_id(&self, prefix: &str) -> String {
        (1..)
            .map(|n| format!("{prefix}_{n}"))
            .find(|id| {
                self.actions.iter().all(|row| row.id != *id)
                    && self.plays().all(|play| play.id != *id)
            })
            .unwrap()
    }

    fn select_fallback(&mut self) {
        let next = self
            .actions
            .first()
            .map(|row| &row.id)
            .or_else(|| self.plays().next().map(|play| &play.id))
            .cloned()
            .unwrap_or_default();
        self.select(&next);
    }

    fn used_limit(&self, id: &str, track: bool) -> Option<&str> {
        let uses_effect = |fx: &DraftEffect| fx.uses(id, track);
        let uses_cost = |costs: &BTreeMap<String, NumberFieldState>| {
            !track
                && costs
                    .get(id)
                    .is_some_and(|cost| engine_number(cost, "Cost") != Ok(0))
        };
        for row in &self.actions {
            let effects_use_limit = match row.roll.as_ref().and_then(|roll| roll.outcomes.as_ref())
            {
                Some(bands) => bands.iter().any(|band| uses_effect(&band.effect)),
                None => uses_effect(&row.hit) || row.miss.as_ref().is_some_and(uses_effect),
            };
            if uses_cost(&row.costs) || effects_use_limit {
                return Some(&row.id);
            }
        }
        self.plays()
            .find(|play| uses_cost(&play.costs) || play.effects.iter().any(uses_effect))
            .map(|play| play.id.as_str())
    }

    pub fn add_track(&mut self, kind: &str) {
        if self.tracks.len() >= 32 {
            return;
        }
        let id = (1..)
            .map(|n| format!("{kind}_{n}"))
            .find(|id| self.tracks.iter().all(|row| row.limit.id != *id))
            .unwrap();
        self.tracks.push(DraftTrack {
            kind: kind.into(),
            limit: DraftResource {
                id,
                label: TextEdit::new(if kind == "clock" {
                    "New clock"
                } else {
                    "New track"
                }),
                initial: number_edit(0),
                maximum: number_edit(4),
            },
        });
        self.changed();
    }

    pub fn remove_track(&mut self, index: usize) {
        let id = &self.tracks[index].limit.id;
        if let Some(used) = self.used_limit(id, true) {
            self.note = format!("{used} uses {id}. Clear that effect before removing it.");
        } else {
            self.tracks.remove(index);
            self.changed();
        }
    }

    pub fn use_outcome_table(&mut self, index: usize) {
        let row = &mut self.actions[index];
        let automatic = row.roll.is_none();
        let roll = row.roll.get_or_insert_with(DraftRoll::default);
        if roll.outcomes.is_some() {
            return;
        }
        let sides = engine_number(&roll.sides, "Die sides")
            .unwrap_or(20)
            .clamp(2, 100);
        let threshold = if automatic {
            1
        } else {
            engine_number(&roll.threshold, "Hit threshold")
                .unwrap_or(1)
                .clamp(1, sides)
        };
        let mut bands = Vec::new();
        if threshold > 1 {
            bands.push(DraftBand {
                id: "miss".into(),
                label: TextEdit::new("Miss"),
                min: number_edit(1),
                max: number_edit(threshold - 1),
                effect: row.miss.take().unwrap_or(DraftEffect::None),
            });
        }
        bands.push(DraftBand {
            id: "hit".into(),
            label: TextEdit::new("Hit"),
            min: number_edit(threshold),
            max: number_edit(sides),
            effect: std::mem::replace(&mut row.hit, DraftEffect::None),
        });
        row.miss = None;
        roll.outcomes = Some(bands);
        self.changed();
    }

    pub fn add_band(&mut self, index: usize) {
        let roll = self.actions[index].roll.as_mut().unwrap();
        let sides = engine_number(&roll.sides, "Die sides")
            .unwrap_or(20)
            .clamp(2, 100);
        let bands = roll.outcomes.as_mut().unwrap();
        if bands.len() >= 32 {
            return;
        }
        let bounds = |row: &DraftBand| {
            Some((
                engine_number(&row.min, "").ok()?,
                engine_number(&row.max, "").ok()?,
            ))
        };
        let (min, max) = if let Some(gap) = (1..=sides).find(|face| {
            !bands
                .iter()
                .filter_map(bounds)
                .any(|(min, max)| (min..=max).contains(face))
        }) {
            (gap, gap)
        } else if let Some((band, (_, max))) = bands
            .iter_mut()
            .filter_map(|row| bounds(row).map(|range| (row, range)))
            .find(|(_, (min, max))| min < max)
        {
            band.max = number_edit(max - 1);
            (max, max)
        } else {
            self.note =
                "Every die face already has its own outcome. Increase the die size to add another."
                    .into();
            return;
        };
        roll.add_band(min, max);
        self.changed();
    }

    pub fn enable_struggle(&mut self, icon: &str) {
        if self.struggle.is_some() {
            return;
        }
        self.struggle = Some(DraftStruggle {
            icons: vec![icon.into()],
            hand: Vec::new(),
            opposition_hand: None,
            cards: Vec::new(),
        });
        self.add_card();
        self.add_play(0, icon);
    }

    pub fn remove_struggle(&mut self) {
        if self.resources.is_empty() || self.actions.is_empty() {
            return;
        }
        self.struggle = None;
        self.select_fallback();
    }

    pub fn add_card(&mut self) {
        let Some(struggle) = &mut self.struggle else {
            return;
        };
        if struggle.cards.len() >= 32 {
            return;
        }
        let Some(icon) = struggle.icons.first() else {
            return;
        };
        let id = (1..)
            .map(|n| format!("card_{n}"))
            .find(|id| struggle.cards.iter().all(|card| card.id != *id))
            .unwrap();
        if struggle.hand.is_empty() {
            struggle.hand.push(id.clone());
        }
        struggle.cards.push(DraftCard {
            id,
            label: TextEdit::new("New card"),
            icons: BTreeMap::from([(icon.clone(), number_edit(1))]),
            plays: Vec::new(),
        });
        self.changed();
    }

    pub fn remove_card(&mut self, index: usize) {
        let count = self.action_count();
        let Some(struggle) = &mut self.struggle else {
            return;
        };
        if struggle.cards.len() <= 1 || count <= struggle.cards[index].plays.len() {
            return;
        }
        let card = struggle.cards.remove(index);
        struggle.hand.retain(|id| id != &card.id);
        if struggle.hand.is_empty() {
            struggle.hand.push(struggle.cards[0].id.clone());
        }
        if let Some(hand) = &mut struggle.opposition_hand {
            hand.retain(|id| id != &card.id);
        }
        if card.plays.iter().any(|play| play.id == self.action) {
            self.select_fallback();
        }
        self.changed();
    }

    pub fn add_play(&mut self, index: usize, icon: &str) {
        let id = self.next_action_id("play");
        let card = &mut self.struggle.as_mut().unwrap().cards[index];
        if card.plays.len() >= 32 {
            return;
        }
        card.plays.push(DraftPlay {
            id: id.clone(),
            label: TextEdit::new("New play"),
            icon: icon.into(),
            icon_cost: number_edit(1),
            costs: BTreeMap::new(),
            effects: [DraftEffect::None, DraftEffect::None, DraftEffect::None],
        });
        self.select(&id);
    }

    pub fn remove_play(&mut self, card: usize, play: usize) {
        if self.action_count() <= 1 {
            return;
        }
        let removed = self.struggle.as_mut().unwrap().cards[card]
            .plays
            .remove(play);
        if self.action == removed.id {
            self.select_fallback();
        }
        self.changed();
    }
}

/// A family a new ruleset can open from. `id` is what gets stored; `name` is the shelf label.
#[derive(Clone, Debug, Deserialize)]
pub struct Family {
    pub id: String,
    pub name: String,
    pub says: String,
    #[serde(default)]
    pub chapters: Vec<Chapter>,
}

/// Soft attack when a place bed first enters the mix (scenario load / new layer).
const SCENE_BED_FADE_IN_MS: u64 = 1800;
const SCENE_BED_FADE_IN_S: f32 = 1.8;

struct SceneBed {
    source: String,
    player: Player,
    /// Plays when the gain is above the recording. The clip player cannot go past 1.
    boost: Option<crate::voice::Voice>,
    /// Final mix gain once a fade-in finishes (may be > 1 when a Voice boost carries it).
    target_gain: f32,
    fade_from: f32,
    fade_started: Option<web_time::Instant>,
    fade_ms: u64,
}

pub struct AbilityDraft {
    pub item: String,
    pub ability: String,
    pub target: Option<String>,
    pub extra: i64,
}

/// Pending port-connect on the Places board.
#[derive(Clone, Debug)]
pub struct BoardConnect {
    pub from: String,
    /// Rubber-band tip in world points.
    pub tip: (f32, f32),
}

/// Inline canvas draft for a new place.
#[derive(Clone, Debug)]
pub struct BoardDraft {
    pub x: f32,
    pub y: f32,
    pub name: TextEdit,
}

/// Saved camera for one scenario.
#[derive(Clone, Debug)]
pub struct BoardView {
    pub pan: (f32, f32),
    pub zoom: f32,
    pub focus: String,
    pub section: usize,
}

/// Target for a branded board context menu.
#[derive(Clone, Debug)]
pub enum BoardMenuKind {
    Canvas { world: (f32, f32) },
    Place { id: String },
    Edge { from: String, to: String },
    Person(String),
    Item(String),
    Threat(String),
    Feature { place: String, id: String },
    Fact(String),
    Sheet(String),
}

/// In-app context menu (Studio kit), not the native OS menu.
#[derive(Clone, Debug)]
pub struct BoardMenu {
    pub kind: BoardMenuKind,
    pub at: PointerPress,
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
    pub stats_use_llm: bool,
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
    /// Your Stuff → Rules, rather than the shop's rule sets.
    pub rules_mine: bool,
    pub asset: AssetKind,
    /// Your Stuff's asset library, rather than the shop's assets.
    pub assets_mine: bool,
    /// Scenarios, rule sets, or assets inside the shop.
    pub shop: ShopSection,
    /// The asset filter while the shop is on Assets.
    pub shop_asset: AssetKind,
    /// The shop work open in the side panel.
    pub shop_pick: Option<String>,
    /// Rule / scenario / asset ids queued from Shop (local cart; nothing is charged).
    pub shop_cart: Vec<String>,
    /// The Community branch of the nav is open.
    pub community_open: bool,
    /// The Shop branch under Community is open (Scenarios / Rule Sets / Assets).
    pub shop_open: bool,
    /// The Your Stuff branch of the nav is open.
    pub stuff_open: bool,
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
    pub desk_line: TextEdit,
    pub desk_invite: TextEdit,
    pub desk_transcription: Option<(
        u16,
        serde_json::Value,
        DeskFace,
        std::sync::mpsc::Receiver<Result<String, String>>,
    )>,
    pub desk_recording: Option<(u16, serde_json::Value, crate::recording::Recording)>,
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

fn typed_setting(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Bool(_) => true,
        serde_json::Value::Number(number) => number.is_i64(),
        serde_json::Value::String(text) => dice_notation(text),
        serde_json::Value::Array(items) => items.iter().all(|item| item.is_string()),
        serde_json::Value::Object(map) => {
            !map.is_empty() && map.values().all(|item| item.as_i64().is_some())
        }
        serde_json::Value::Null => false,
    }
}

fn dice_notation(text: &str) -> bool {
    let Some((count, sides)) = text.split_once('d') else {
        return false;
    };
    count.chars().all(|ch| ch.is_ascii_digit())
        && sides.chars().all(|ch| ch.is_ascii_digit())
        && !count.is_empty()
        && !sides.is_empty()
        && count.parse::<u32>().unwrap_or(0) >= 1
        && sides.parse::<u32>().unwrap_or(0) >= 2
}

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
            stats_use_llm: false,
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
            shop: ShopSection::Scenarios,
            shop_asset: AssetKind::Shelf,
            shop_pick: None,
            shop_cart: Vec::new(),
            community_open: true,
            shop_open: true,
            stuff_open: false,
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
            draft_family: "ember".into(),
            families,
            name_edit: TextEdit::new(""),
            body_edit: TextEdit::new(""),
            drafts: HashMap::new(),
            audio_menu: String::new(),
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
            desk_line: TextEdit::new(""),
            desk_invite: TextEdit::new(""),
            desk_transcription: None,
            desk_recording: None,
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
            Surface::Library => "Scenarios".into(),
            Surface::News => "News".into(),
            Surface::Custom => "Custom Scenarios".into(),
            Surface::Assets => "Assets".into(),
            Surface::PackImport => "Pack Import".into(),
            Surface::Account => "Account".into(),
            Surface::Users => "Users".into(),
            Surface::Review => "Store review".into(),
            Surface::Desk => self.desk_heading(),
            Surface::Board => self
                .open_scenario()
                .map(|s| s.title.clone())
                .unwrap_or_else(|| "Scenario".into()),
            Surface::Rules => self
                .open_book_doc()
                .map(|b| b.name.clone())
                .unwrap_or_else(|| "Rulesets".into()),
        }
    }

    /// The table's toolbar: the ruleset, then the scenario. Player and GM stay on the face toggle.
    fn desk_heading(&self) -> String {
        let ruleset = self.desk_ruleset_name();
        let scenario = self.desk_scenario_title();
        match (ruleset, scenario) {
            (Some(ruleset), Some(scenario)) => format!("{ruleset}: {scenario}"),
            (Some(ruleset), None) => ruleset,
            (None, Some(scenario)) => scenario,
            (None, None) => match self.desk_face {
                DeskFace::Player => "Player".into(),
                DeskFace::Gm => "GM".into(),
            },
        }
    }

    fn desk_scenario_title(&self) -> Option<String> {
        let live = self
            .table_state
            .as_ref()
            .and_then(|state| json_text(state, "scenario"));
        if live.is_some() {
            return live;
        }
        let id = self.table.scenario.as_deref()?;
        self.scenarios
            .iter()
            .find(|scene| scene.id == id)
            .map(|scene| scene.title.clone())
            .filter(|title| !title.is_empty())
    }

    fn desk_ruleset_name(&self) -> Option<String> {
        if let Some(name) = self
            .table_state
            .as_ref()
            .and_then(|state| state.get("system"))
            .and_then(|system| json_text(system, "name"))
        {
            return Some(name);
        }
        let id = self
            .table_state
            .as_ref()
            .and_then(|state| json_text(state, "ruleset"))
            .or_else(|| {
                let id = self.table.scenario.as_deref()?;
                self.scenarios
                    .iter()
                    .find(|scene| scene.id == id)
                    .map(|scene| scene.ruleset.clone())
                    .filter(|ruleset| !ruleset.is_empty())
            })?;
        self.books
            .iter()
            .find(|book| book.id == id)
            .map(|book| book.name.clone())
            .filter(|name| !name.is_empty())
            .or_else(|| Some(self.family_name(&id)))
    }

    /// Drop pending campaign confirm when leaving a page. Flash toasts keep fading on their own.
    pub(crate) fn enter_surface(&mut self, next: Surface) {
        if self.surface != next {
            crate::chargen::leave(self);
            // A running scenario takes the window: app navigation folds away and
            // the table panel runs narrower so the story keeps its reading width.
            if next == Surface::Desk {
                self.inspector_before_desk = Some(self.inspector.width());
                self.inspector
                    .set_width(self.inspector.width().min(DESK_PANEL_W));
                self.nav_before_desk = Some(self.sidebar.is_open());
                self.sidebar.set_open(false);
            } else if self.surface == Surface::Desk {
                if let Some(width) = self.inspector_before_desk.take() {
                    self.inspector.set_width(width);
                }
                if let Some(open) = self.nav_before_desk.take() {
                    self.sidebar.set_open(open);
                }
            }
            if self.surface == Surface::Board && self.section == Section::Stats {
                self.apply_stats_inspector_chrome(Section::Locations);
                self.section = Section::Locations;
            }
            if self.confirm_new_for.is_some() {
                self.confirm_new_for = None;
                if crate::shell::is_campaign_confirm(&self.status) {
                    self.status.clear();
                }
            }
            if crate::shell::is_flash_status(&self.status) {
                self.status.clear();
            }
        }
        self.surface = next;
        if matches!(
            next,
            Surface::Library | Surface::Rules | Surface::Custom | Surface::Exchange
        ) {
            self.refresh_store(false);
        }
    }

    /// Remember which page raised the current status so other pages do not inherit it.
    pub fn note_status_page(&mut self) {
        if self.status != self.status_seen {
            self.status_seen = self.status.clone();
            self.status_page = self.surface;
        }
    }

    /// Status for the page on screen: a fresh message, or one raised on this page.
    pub fn page_status(&self) -> &str {
        if self.status != self.status_seen || self.status_page == self.surface {
            crate::shell::visible_status(self.surface, &self.status)
        } else {
            ""
        }
    }

    /// Show a top-center pill that fades away. Does not stick in page status.
    pub fn show_flash(&mut self, text: impl Into<String>) {
        let text = text.into();
        if text.trim().is_empty() {
            return;
        }
        self.flash_seq = self.flash_seq.wrapping_add(1);
        self.flash = Some(FlashNotice {
            text,
            at: web_time::Instant::now(),
            seq: self.flash_seq,
        });
    }

    /// Lift one-shot status into the flash pill so shelves and the toolbar stay clean.
    pub fn promote_flash_status(&mut self) -> bool {
        if !crate::shell::is_flash_status(&self.status) {
            return false;
        }
        let text = std::mem::take(&mut self.status);
        self.show_flash(text);
        true
    }

    /// Advance flash fade; clear when finished. Returns true while a pill is alive.
    pub fn tick_flash(&mut self) -> bool {
        let Some(flash) = self.flash.as_ref() else {
            return false;
        };
        if crate::shell::flash_opacity(flash.at) <= 0.0 {
            self.flash = None;
            return false;
        }
        true
    }

    pub fn show_library(&mut self) {
        self.community_open = true;
        self.shop_open = true;
        self.enter_surface(Surface::Library);
        self.shop_pick = None;
        if self.scenario.is_none() {
            self.scenario = self
                .scenarios
                .iter()
                .find(|scene| self.in_shop_scenario(scene))
                .map(|scene| scene.id.clone());
        }
        self.selection = match self.scenario.clone() {
            Some(id) => Selection::Scenario(id),
            None => Selection::None,
        };
        self.load_fields();
    }

    pub fn show_home(&mut self) {
        self.enter_surface(Surface::Home);
    }

    pub fn show_play(&mut self) {
        self.enter_surface(Surface::Play);
        if self.table.scenario.is_none() {
            self.table.scenario = self
                .scenario
                .clone()
                .or_else(|| self.scenarios.first().map(|scene| scene.id.clone()));
        }
        if self.scenario.is_none() {
            self.scenario = self.table.scenario.clone();
        }
    }

    pub fn show_exchange(&mut self) {
        self.community_open = true;
        self.shop_open = true;
        self.enter_surface(Surface::Exchange);
    }

    pub fn show_shop(&mut self, section: ShopSection) {
        self.show_exchange();
        self.shop = section;
        self.shop_pick = None;
    }

    pub fn pick_shop(&mut self, id: &str) {
        self.shop_pick = Some(id.to_string());
    }

    pub fn show_news(&mut self) {
        self.community_open = true;
        self.enter_surface(Surface::News);
        self.refresh_news(false);
    }

    pub fn show_custom(&mut self) {
        self.stuff_open = true;
        self.enter_surface(Surface::Custom);
        if self.scenario.is_none() {
            self.scenario = self.scenarios.first().map(|scene| scene.id.clone());
        }
    }

    pub fn show_assets(&mut self, mine: bool, kind: AssetKind) {
        if mine {
            self.stuff_open = true;
        } else {
            self.community_open = true;
            self.shop_open = true;
        }
        self.enter_surface(Surface::Assets);
        self.assets_mine = mine;
        self.asset = kind;
    }

    pub fn show_my_rules(&mut self) {
        if !self.keep_rules_draft() {
            return;
        }
        self.stuff_open = true;
        self.enter_surface(Surface::Rules);
        self.rules_mine = true;
        self.book = None;
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = false;
        self.design_pick = None;
        self.selection = Selection::None;
        self.load_fields();
    }

    /// The ruleset-nav row on screen: the one open on a ruleset, or the one waiting
    /// for you to pick a ruleset. The written book is none of these rows.
    pub fn design_tool(&self) -> Option<DesignTool> {
        if self.surface != Surface::Rules || !self.rules_mine {
            return None;
        }
        if self.book.is_none() {
            return self.design_pick;
        }
        if self.screens {
            if self
                .drafts
                .get("@screens.settings_tab")
                .is_some_and(|edit| edit.text == "Characters")
            {
                return Some(DesignTool::Characters);
            }
            return Some(DesignTool::Table);
        }
        if self.kit {
            return Some(DesignTool::Kit);
        }
        if self.engine {
            let pane = self
                .drafts
                .get("@engine.pane")
                .map(|edit| edit.text.as_str())
                .unwrap_or("");
            if pane == "values" {
                return Some(DesignTool::Values);
            }
            if self.rules_focus() == "try" {
                return Some(DesignTool::TryIt);
            }
            return Some(DesignTool::Engine);
        }
        if self.world {
            return Some(DesignTool::World);
        }
        if self.overview {
            return Some(DesignTool::Overview);
        }
        match self.rules_focus() {
            "scenario" => Some(DesignTool::Scenario),
            "review" => Some(DesignTool::Review),
            "gm" => Some(DesignTool::GmDesk),
            "book" => Some(DesignTool::Book),
            _ => None,
        }
    }

    fn rules_focus(&self) -> &str {
        self.drafts
            .get("@rules.focus")
            .map(|edit| edit.text.as_str())
            .unwrap_or("")
    }

    /// Drop the map and any nav focus so a tool or the book can take the page.
    fn rest_rules_nav(&mut self) {
        self.overview = false;
        if let Some(edit) = self.drafts.get_mut("@rules.focus") {
            edit.text.clear();
        }
    }

    /// Sidebar → a ruleset-nav row. Keeps the ruleset that is open; otherwise the shelf asks which.
    pub fn show_design(&mut self, tool: DesignTool) {
        if self.book.is_none() {
            if !self.keep_rules_draft() {
                return;
            }
            self.stuff_open = true;
            self.enter_surface(Surface::Rules);
            self.rules_mine = true;
            self.archived_view = false;
            self.screens = false;
            self.engine = false;
            self.world = false;
            self.kit = false;
            self.overview = false;
            self.design_pick = Some(tool);
            self.selection = Selection::None;
            self.load_fields();
            return;
        }
        self.design_pick = None;
        self.rules_mine = true;
        // Coming into a ruleset from elsewhere, the sidebar's own groups need the room.
        // Moving between its pages never changes what the author left open.
        if self.design_tool().is_none() {
            self.community_open = false;
        }
        self.open_design_tool(tool);
    }

    /// How many records a design page holds, read from the open ruleset. The sidebar
    /// shows it beside the page name.
    /// Procedures, typed settings, sheets, objects, and places. Overview and the rail share this.
    pub fn rules_index(&self) -> Option<RulesIndex> {
        let book = self.open_book_doc()?;
        Some(RulesIndex {
            procedures: {
                let mut ids = std::collections::BTreeSet::new();
                let take = |ids: &mut std::collections::BTreeSet<String>,
                            rows: &[serde_json::Value]| {
                    for row in rows {
                        if let Some(id) = row
                            .get("id")
                            .and_then(|value| value.as_str())
                            .filter(|id| !id.is_empty())
                        {
                            ids.insert(id.to_string());
                        }
                    }
                };
                if let Some(rows) = book
                    .mechanics
                    .get("procedures")
                    .and_then(|doc| doc.get("procedures"))
                    .and_then(|value| value.as_array())
                {
                    take(&mut ids, rows);
                }
                if let Some(rows) = book
                    .mechanics
                    .get("catalogue")
                    .and_then(|value| value.as_array())
                {
                    take(&mut ids, rows);
                }
                ids.len()
            },
            values: book
                .mechanics
                .iter()
                .filter(|(key, value)| {
                    key.as_str() != "procedures"
                        && key.as_str() != "catalogue"
                        && typed_setting(value)
                })
                .count(),
            characters: book.characters.len()
                + book
                    .character_library
                    .get("shipped")
                    .and_then(|value| value.as_array())
                    .map_or(0, Vec::len),
            objects: ["items", "npcs", "enemies", "puzzles", "tokens"]
                .iter()
                .map(|kind| book.kit.table(kind).len())
                .sum(),
            world: book.world.as_object().map_or(0, |map| map.len()),
            book: book
                .chapters
                .iter()
                .map(|chapter| chapter.entries.len())
                .sum(),
        })
    }

    pub fn design_count(&self, tool: DesignTool) -> Option<usize> {
        if let crate::compiler_status::CompilerView::Ready {
            procedures, values, ..
        } = crate::compiler_status::view(self)
        {
            let compiled = match tool {
                DesignTool::Engine | DesignTool::TryIt => Some(procedures),
                DesignTool::Values => Some(values),
                _ => None,
            };
            if let Some(count) = compiled {
                return (count > 0).then_some(count);
            }
        }
        let index = self.rules_index()?;
        let count = match tool {
            DesignTool::Engine | DesignTool::TryIt => index.procedures,
            DesignTool::Values => index.values,
            DesignTool::Characters => index.characters,
            DesignTool::Kit => index.objects,
            DesignTool::World => index.world,
            DesignTool::Book => index.book,
            _ => 0,
        };
        (count > 0).then_some(count)
    }

    /// Generated book sections. Each one names the entity it was read from.
    pub fn generated_reading(&self) -> Vec<ReadingSection> {
        let Some(book) = self.open_book_doc() else {
            return Vec::new();
        };
        let mut sections = Vec::new();
        let mut seen = HashSet::new();
        if let Some(rows) = book
            .mechanics
            .get("procedures")
            .and_then(|doc| doc.get("procedures"))
            .and_then(|value| value.as_array())
        {
            for row in rows {
                let id = row.get("id").and_then(|value| value.as_str()).unwrap_or("");
                if id.is_empty() || !seen.insert(id.to_string()) {
                    continue;
                }
                let title = row
                    .get("label")
                    .and_then(|value| value.as_str())
                    .filter(|text| !text.is_empty())
                    .unwrap_or(id);
                sections.push(ReadingSection {
                    id: id.to_string(),
                    title: title.to_string(),
                    generated: format!("{title}."),
                    owner: format!("procedures.{id}"),
                    kind: "procedure".into(),
                });
            }
        }
        for (key, value) in &book.mechanics {
            if key == "procedures" || !typed_setting(value) || !seen.insert(key.clone()) {
                continue;
            }
            sections.push(ReadingSection {
                id: key.clone(),
                title: key.clone(),
                generated: format!("{key} starts at {value}."),
                owner: format!("rules.{key}"),
                kind: "value".into(),
            });
        }
        for character in &book.characters {
            let id = character
                .get("id")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            if id.is_empty() || !seen.insert(id.to_string()) {
                continue;
            }
            let title = character
                .get("name")
                .and_then(|value| value.as_str())
                .filter(|text| !text.is_empty())
                .unwrap_or(id);
            sections.push(ReadingSection {
                id: id.to_string(),
                title: title.to_string(),
                generated: format!("{title} is read from characters.{id}."),
                owner: format!("characters.{id}"),
                kind: "character".into(),
            });
        }
        for kind in [
            "items", "cards", "tokens", "dice", "enemies", "npcs", "puzzles",
        ] {
            for (id, row) in book.kit.table(kind) {
                if id.is_empty() || !seen.insert(id.clone()) {
                    continue;
                }
                let title = row
                    .get("name")
                    .or_else(|| row.get("label"))
                    .and_then(|value| value.as_str())
                    .filter(|text| !text.is_empty())
                    .unwrap_or(id);
                sections.push(ReadingSection {
                    id: id.clone(),
                    title: title.to_string(),
                    generated: format!("{title} is read from kit.{kind}.{id}."),
                    owner: format!("kit.{kind}.{id}"),
                    kind: "object".into(),
                });
            }
        }
        if let Some(world) = book.world.as_object() {
            for bucket in ["climates", "places", "conditions"] {
                let Some(rows) = world.get(bucket).and_then(|value| value.as_object()) else {
                    continue;
                };
                for (id, row) in rows {
                    if id.is_empty() || !seen.insert(id.clone()) {
                        continue;
                    }
                    let title = row
                        .get("label")
                        .or_else(|| row.get("name"))
                        .and_then(|value| value.as_str())
                        .filter(|text| !text.is_empty())
                        .unwrap_or(id);
                    sections.push(ReadingSection {
                        id: id.clone(),
                        title: title.to_string(),
                        generated: format!("{title} is read from world.{bucket}.{id}."),
                        owner: format!("world.{bucket}.{id}"),
                        kind: "place".into(),
                    });
                }
            }
        }
        sections
    }

    /// The rule a sentence was written against, so a later edit can be seen.
    pub fn section_snapshot(&self, id: &str) -> String {
        let Some(book) = self.open_book_doc() else {
            return String::new();
        };
        if let Some(row) = book
            .mechanics
            .get("procedures")
            .and_then(|doc| doc.get("procedures"))
            .and_then(|value| value.as_array())
            .and_then(|rows| {
                rows.iter()
                    .find(|row| row.get("id").and_then(|value| value.as_str()) == Some(id))
            })
        {
            return serde_json::to_string(row).unwrap_or_default();
        }
        if let Some(value) = book.mechanics.get(id).filter(|value| typed_setting(value)) {
            return serde_json::to_string(value).unwrap_or_default();
        }
        self.generated_reading()
            .into_iter()
            .find(|section| section.id == id)
            .map(|section| section.owner)
            .unwrap_or_default()
    }

    pub fn advice_text(&self, id: &str) -> String {
        self.open_book_doc()
            .and_then(|book| book.advice.iter().find(|note| note.id == id))
            .map(|note| note.text.clone())
            .unwrap_or_default()
    }

    pub fn advice_is_stale(&self, id: &str) -> bool {
        let rule = self
            .open_book_doc()
            .and_then(|book| book.advice.iter().find(|note| note.id == id))
            .map(|note| note.rule.clone())
            .unwrap_or_default();
        !rule.is_empty() && rule != self.section_snapshot(id)
    }

    pub fn seed_book_notes(&mut self) {
        let notes: Vec<(String, String)> = self
            .generated_reading()
            .into_iter()
            .map(|section| (section.id.clone(), self.advice_text(&section.id)))
            .collect();
        for (id, text) in notes {
            let key = format!("@book.note.{id}");
            if !self.drafts.contains_key(&key) {
                self.drafts.insert(key, TextEdit::new(&text));
            }
        }
    }

    /// Store the author's sentence. The procedure document is left alone.
    pub fn write_book_note(&mut self, id: &str) {
        if !self.book_editable() || id.is_empty() {
            return;
        }
        let text = self
            .drafts
            .get(&format!("@book.note.{id}"))
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let snapshot = self.section_snapshot(id);
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        if let Some(note) = book.advice.iter_mut().find(|note| note.id == id) {
            note.text = text;
        } else {
            book.advice.push(BookNote {
                id: id.to_string(),
                text,
                rule: snapshot,
            });
        }
        self.dirty = true;
    }

    pub fn open_reading(&mut self, kind: &str, id: &str) {
        crate::find::remember(self);
        match kind {
            "procedure" => self.open_named_procedure(id),
            "value" => self.show_engine_values(),
            "character" => self.show_characters(),
            "object" => self.show_kit(),
            _ => self.show_world(),
        }
    }

    /// The toolbar trail on a ruleset page: the ruleset, then where in it.
    pub fn ruleset_crumb(&self) -> Option<(String, String)> {
        let tool = self.design_tool()?;
        let book = self.open_book_doc()?;
        Some((book.name.clone(), tool.label().to_string()))
    }

    pub(crate) fn open_design_tool(&mut self, tool: DesignTool) {
        match tool {
            DesignTool::Table => self.show_table_designer(),
            DesignTool::Kit => self.show_kit(),
            DesignTool::Engine => self.show_engine_procedures(),
            DesignTool::World => self.show_world(),
            DesignTool::Overview => self.show_overview(),
            DesignTool::Values => self.show_engine_values(),
            DesignTool::Characters => self.show_characters(),
            DesignTool::Book => self.show_book_nav(),
            DesignTool::Scenario => self.show_ruleset_scenario(),
            DesignTool::TryIt => self.show_try_it(),
            DesignTool::Review => self.show_rules_review(),
            DesignTool::GmDesk => self.show_gm_desk(),
        }
    }

    pub fn show_overview(&mut self) {
        self.enter_surface(Surface::Rules);
        self.rest_rules_nav();
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = true;
        self.selection = Selection::None;
        if let Some(name) = self.open_book_doc().map(|book| book.name.clone()) {
            self.draft_mut("overview-ruleset-name").text = name;
        }
    }

    pub fn show_engine_procedures(&mut self) {
        self.show_engine();
        self.draft_mut("@engine.pane").text = "procedures".into();
        self.draft_mut("@engine.group").text.clear();
        self.draft_mut("@engine.proc").text.clear();
        self.draft_mut("@rules.focus").text.clear();
    }

    pub fn show_engine_values(&mut self) {
        self.show_engine();
        self.draft_mut("@engine.pane").text = "values".into();
        self.draft_mut("@rules.focus").text.clear();
        self.seed_ruling_drafts();
    }

    pub fn show_characters(&mut self) {
        self.show_screens();
        self.draft_mut("@screens.settings_tab").text = "Characters".into();
    }

    pub fn show_table_designer(&mut self) {
        self.show_screens();
        if self
            .drafts
            .get("@screens.settings_tab")
            .is_some_and(|edit| edit.text == "Characters")
        {
            self.draft_mut("@screens.settings_tab").text = "Cover".into();
        }
    }

    /// The written book: chapters, rules, and the other authoring sub-pages.
    pub fn show_book_nav(&mut self) {
        self.enter_surface(Surface::Rules);
        let chapter = if self
            .open_book_doc()
            .is_some_and(|book| book.chapters.iter().any(|c| c.id == self.chapter))
        {
            self.chapter.clone()
        } else {
            self.open_book_doc()
                .and_then(|book| book.chapters.first().map(|c| c.id.clone()))
                .unwrap_or_default()
        };
        self.open_chapter(&chapter);
        if self.compiles_from_rules() {
            self.seed_book_notes();
        }
    }

    /// GM Desk. A running table opens the live face. Otherwise the ruleset's scenes
    /// stay on the authoring page until a table is started.
    pub fn show_gm_desk(&mut self) {
        if self.desk.is_some() {
            self.show_desk(DeskFace::Gm);
            return;
        }
        self.enter_surface(Surface::Rules);
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = false;
        self.rest_rules_nav();
        self.draft_mut("@rules.focus").text = "gm".into();
        self.selection = Selection::None;
    }

    pub fn show_ruleset_scenario(&mut self) {
        self.enter_surface(Surface::Rules);
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = false;
        self.selection = Selection::None;
        self.draft_mut("@rules.focus").text = "scenario".into();
    }

    pub fn show_try_it(&mut self) {
        let selected = self
            .drafts
            .get("@engine.proc")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let id = self.open_book_doc().and_then(|book| {
            let rows = book
                .mechanics
                .get("procedures")
                .and_then(|doc| doc.get("procedures"))
                .and_then(|value| value.as_array())?;
            let chosen = if !selected.is_empty()
                && rows.iter().any(|row| {
                    row.get("id").and_then(|value| value.as_str()) == Some(selected.as_str())
                }) {
                selected
            } else {
                rows.first()
                    .and_then(|row| row.get("id"))
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            (!chosen.is_empty()).then_some(chosen)
        });
        self.show_engine_procedures();
        self.draft_mut("@rules.focus").text = "try".into();
        if let Some(id) = id {
            self.draft_mut("@engine.proc").text = id;
            self.draft_mut("@engine.tab").text = "steps".into();
        }
    }

    pub fn show_rules_review(&mut self) {
        self.show_book_nav();
        self.draft_mut("@rules.focus").text = "review".into();
    }

    /// Open one procedure on the Engine page, the way the overview map does.
    pub fn open_named_procedure(&mut self, id: &str) {
        self.show_engine_procedures();
        crate::procedure_ui::open_procedure(self, id);
    }

    /// Back to the ruleset picker for the tool that is open.
    pub fn change_design_ruleset(&mut self) {
        let Some(tool) = self.design_tool() else {
            return;
        };
        if !self.keep_rules_draft() {
            return;
        }
        self.book = None;
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = false;
        self.design_pick = Some(tool);
        self.selection = Selection::None;
        self.load_fields();
    }

    /// Sidebar → Rules. From inside a Design tool this returns to the same ruleset's book;
    /// otherwise it opens the shelf.
    pub fn show_rules_book_or_shelf(&mut self) {
        if self.surface == Surface::Rules
            && self.book.is_some()
            && self
                .design_tool()
                .is_some_and(|tool| tool != DesignTool::Book)
        {
            let chapter = self
                .open_book_doc()
                .and_then(|book| {
                    book.chapters
                        .iter()
                        .find(|c| c.id == self.chapter)
                        .or(book.chapters.first())
                })
                .map(|c| c.id.clone())
                .unwrap_or_default();
            self.open_chapter(&chapter);
            return;
        }
        self.show_my_rules();
    }

    pub fn set_company(&mut self, company: Company) {
        self.table.company = Some(company);
        if company == Company::Solo {
            self.table.guide = Guide::Ai;
        }
        self.enter_surface(Surface::Play);
        self.status.clear();
    }

    pub fn set_guide(&mut self, guide: Guide) {
        if self.table.company == Some(Company::Solo) && guide == Guide::Human {
            self.table.guide = Guide::Ai;
            self.status = "Solo play is with the AI GM.".into();
            return;
        }
        self.table.guide = guide;
        self.status.clear();
    }

    pub fn pick_table_scenario(&mut self, id: &str) {
        self.table.scenario = Some(id.to_string());
        self.scenario = Some(id.to_string());
    }

    pub fn set_table(&mut self) -> bool {
        if self.table.company.is_none() {
            self.status = "Choose solo or a group.".into();
            return false;
        }
        let Some(id) = self.table.scenario.clone() else {
            self.status = "Pick a scenario for the table.".into();
            return false;
        };
        let title = self
            .scenarios
            .iter()
            .find(|scene| scene.id == id)
            .map(|scene| scene.title.clone())
            .unwrap_or(id);
        let company = match self.table.company {
            Some(Company::Solo) => "Solo",
            Some(Company::Group) => "A group",
            None => "No table",
        };
        let guide = match self.table.guide {
            Guide::Ai => "AI GM",
            Guide::Human => "human GM",
        };
        self.status = format!("{title}. {company}, {guide}.");
        true
    }

    /// Record the table, start its engine, and open the desk that already runs this ruleset.
    pub fn play_table(&mut self) {
        self.confirm_new_for = None;
        self.open_table(false);
    }

    pub fn new_campaign(&mut self) {
        let Some(id) = self.table.scenario.clone() else {
            self.status = "Pick a scenario for the table.".into();
            return;
        };
        if self.confirm_new_for.as_ref() != Some(&id) {
            self.confirm_new_for = Some(id);
            self.status = "Start a new campaign? Your existing campaign stays saved.".into();
            return;
        }
        self.confirm_new_for = None;
        self.open_table(true);
    }

    fn open_table(&mut self, fresh: bool) {
        self.keep_account();
        if !self.set_table() {
            return;
        }
        let Some(id) = self.table.scenario.clone() else {
            return;
        };
        let Some(scene) = self.scenarios.iter().find(|scene| scene.id == id) else {
            self.status = "Pick a scenario for the table.".into();
            return;
        };
        let file = scene.file.clone();
        let title = scene.title.clone();
        if file.is_empty() {
            self.status = format!("{title} has no scenario file.");
            return;
        }
        let guide = self.table.guide;
        #[cfg(test)]
        {
            let _ = (guide, file, fresh);
            return;
        }
        #[cfg(not(test))]
        {
            if crate::table::launching() {
                self.status = "The table is still starting.".into();
                return;
            }
            if crate::table::busy() {
                self.status =
                    "Wait for the current table action before switching campaigns.".into();
                return;
            }
            if self.editor_dirty {
                self.status =
                    "Save or discard the live editor draft before switching campaigns.".into();
                return;
            }
            let face = if guide == Guide::Human {
                DeskFace::Gm
            } else {
                DeskFace::Player
            };
            // The page's own table is the only one a browser can sit at; the host
            // starts tables, and this one switches scenario in place. Shared-token
            // party tables refuse /api/launch without the GM cookie, so Play hands
            // the pick to /gm and finishes after the desk page loads.
            #[cfg(target_arch = "wasm32")]
            {
                let desk = self.desk.get_or_insert_with(crate::table::page);
                if fresh || desk.scenario_id != id {
                    match desk.switch(&file, &id, fresh) {
                        Ok(()) => {}
                        Err(err) if crate::net::needs_gm_desk(&err) => {
                            if let Err(store_err) =
                                crate::net::stash_pending_switch(&file, &id, fresh)
                            {
                                self.status = store_err;
                                return;
                            }
                            self.status = "Opening the GM desk to change this party table…".into();
                            if let Err(nav_err) = crate::net::go_to("/gm") {
                                self.status = nav_err;
                            }
                            return;
                        }
                        Err(err) => {
                            self.status = err;
                            return;
                        }
                    }
                }
                self.seat_desk(face, &title);
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let mut launch = self.account.launch();
                launch.manual = guide == Guide::Human;
                launch.lan = self.table.company == Some(Company::Group);
                let reuse = self.desk.as_ref().is_some_and(|desk| desk.uses(&launch));
                if reuse
                    && !fresh
                    && self
                        .desk
                        .as_ref()
                        .is_some_and(|desk| desk.scenario_id == id)
                {
                    self.desk_face = face;
                    self.reveal_desk();
                    return;
                }
                if reuse {
                    if let Err(err) = self.desk.as_mut().unwrap().switch(&file, &id, fresh) {
                        self.status = err;
                        return;
                    }
                } else {
                    self.desk = None;
                    crate::table::start_in_background(&file, &id, &launch, fresh);
                    self.starting_table = Some((face, title.clone()));
                    self.status = format!("Starting {title}…");
                    return;
                }
                self.seat_desk(face, &title);
            }
        }
    }

    /// Collect a table server started in the background and open its desk.
    pub fn take_started_table(&mut self) -> bool {
        let Some(result) = crate::table::take_started() else {
            return false;
        };
        let Some((face, title)) = self.starting_table.take() else {
            return true;
        };
        match result {
            Ok(desk) => {
                self.desk = Some(desk);
                self.seat_desk(face, &title);
            }
            Err(err) => {
                let lower = err.to_ascii_lowercase();
                let hint = if lower.contains("provider")
                    || lower.contains("ollama")
                    || lower.contains("model")
                {
                    " The GM's model isn't reachable. Start it, or choose Offline in Account to play now."
                } else {
                    ""
                };
                self.status = format!("{title} did not start: {err}{hint}");
            }
        }
        true
    }

    #[cfg_attr(test, allow(dead_code))]
    fn seat_desk(&mut self, face: DeskFace, title: &str) {
        self.desk_face = face;
        self.desk_ability = None;
        self.desk_theater_seen = [None, None];
        self.desk_reaction = None;
        self.desk_terminal_dismissed = false;
        self.desk_reset_confirm = false;
        self.table_state = None;
        self.desk_at = None;
        self.forge_seeded = false;
        self.forge_hp = 15;
        self.forge_sanity = 10;
        self.forge_slots.clear();
        self.ensure_forge_slots();
        self.dice_mark.clear();
        self.dice_until = None;
        self.theater_dice_until = None;
        self.dice_tumble_at = None;
        self.theater_dice_mark = None;
        self.clear_dice_sfx();
        crate::table::clear_seat();
        self.enter_surface(Surface::Desk);
        self.status = format!("{title} is on the table.");
        self.refresh_desk();
    }

    /// Notice a table server that exited on its own, and say how to bring it back.
    pub fn check_host(&mut self) -> bool {
        let Some(reason) = self.desk.as_mut().and_then(|desk| desk.stopped()) else {
            return false;
        };
        self.desk = None;
        self.table_state = None;
        if self.surface == Surface::Desk {
            self.enter_surface(Surface::Play);
        }
        self.status = format!("The table stopped: {reason}. Press Play to start it again.");
        true
    }

    pub fn reveal_desk(&mut self) {
        if self.desk.is_none() {
            self.status = "Play a scenario to open the desk.".into();
            return;
        }
        self.enter_surface(Surface::Desk);
        self.refresh_desk();
    }

    pub fn join_desk(&mut self) {
        // Another table is another page in the browser.
        #[cfg(target_arch = "wasm32")]
        {
            let invite = self.desk_invite.text.trim().to_string();
            if !invite.starts_with("http://") && !invite.starts_with("https://") {
                self.status = "Paste the invite link the host shared.".into();
                return;
            }
            if let Err(error) = crate::net::go_to(&invite) {
                self.status = error;
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.join_local_desk();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn join_local_desk(&mut self) {
        if self.desk.is_some() {
            self.status = "Disconnect from the current table before joining another.".into();
            return;
        }
        if crate::table::busy() {
            self.status = "Wait for the current table request to finish.".into();
            return;
        }
        match crate::table::join_local(&self.desk_invite.text) {
            Ok(desk) => {
                crate::table::clear_seat();
                self.desk = Some(desk);
                self.table_state = None;
                self.desk_invite = TextEdit::new("");
                self.desk_tab.clear();
                self.desk_theater_seen = [None, None];
                self.desk_at = None;
                self.status = "Connected as a guest.".into();
                self.show_desk(DeskFace::Player);
            }
            Err(error) => self.status = error,
        }
    }

    pub fn disconnect_guest(&mut self) {
        if crate::table::busy() || !self.desk.as_ref().is_some_and(|desk| desk.is_guest()) {
            return;
        }
        self.desk = None;
        self.table_state = None;
        self.desk_line = TextEdit::new("");
        crate::table::clear_seat();
        self.enter_surface(Surface::Library);
        self.status = "Disconnected from the table.".into();
    }

    pub fn open_player_desk(&mut self) {
        if self.desk.is_none() {
            self.play_table();
        }
        self.show_desk(DeskFace::Player);
    }

    pub fn open_gm_desk(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            if self.desk.as_ref().is_some_and(|desk| desk.is_guest()) {
                self.status = "Only the host can open the GM desk.".into();
                return;
            }
            // The GM cookie is set by the /gm page, not by flipping the desk face.
            if !self.desk.as_ref().is_some_and(|desk| desk.is_gm_page()) {
                if let Err(err) = crate::net::go_to("/gm") {
                    self.status = err;
                }
                return;
            }
        }
        if self.desk.is_none() {
            self.play_table();
        }
        self.show_desk(DeskFace::Gm);
    }

    /// Solo play with the AI GM keeps the GM screen out of reach so the scenario stays unspoiled.
    pub fn gm_screen_hidden(&self) -> bool {
        if self.desk.as_ref().is_some_and(|desk| desk.is_gm_page()) {
            return false;
        }
        self.table.company == Some(Company::Solo) && self.table.guide == Guide::Ai
    }

    pub(crate) fn show_desk(&mut self, face: DeskFace) {
        if face == DeskFace::Gm && self.desk.as_ref().is_some_and(|desk| desk.is_guest()) {
            self.status = "Only the host can open the GM desk.".into();
            return;
        }
        if face == DeskFace::Gm && self.gm_screen_hidden() {
            self.status =
                "Solo play hides the GM screen. Choose Group on the Play page to open it.".into();
            return;
        }
        if self.desk_face != face {
            if self.desk_recording.is_some() {
                self.cancel_recording();
            }
            self.desk_tab.clear();
        }
        self.desk_face = face;
        if self.desk.is_none() {
            return;
        }
        self.enter_surface(Surface::Desk);
        self.fit_gm_workspace(face == DeskFace::Gm);
        self.desk_at = None;
        self.refresh_desk();
    }

    /// The GM workspace narrows the inspector so the world browser and stage get the room.
    pub fn fit_gm_workspace(&mut self, gm: bool) {
        if gm {
            self.inspector.set_open(true);
            self.inspector
                .set_width(self.inspector.width().min(GM_PANEL_W));
        } else {
            self.inspector
                .set_width(DESK_PANEL_W.min(self.inspector_before_desk.unwrap_or(DESK_PANEL_W)));
        }
    }

    pub fn set_desk_tab(&mut self, id: &str) {
        self.desk_tab = id.to_string();
        self.rail_pulse.insert(id.to_string(), 0);
        if let Some(state) = self.table_state.clone() {
            let attn = crate::desk::rail_attention(id, &state);
            self.rail_ack.insert(id.to_string(), attn);
        }
    }

    pub fn set_desk_journal(&mut self, id: &str) {
        self.desk_journal = id.to_string();
    }

    pub fn set_desk_story(&mut self, mode: &str) {
        if mode == "log" || mode == "narrative" {
            self.desk_story = mode.to_string();
        }
    }

    pub fn journal_open(&self, id: &str) -> bool {
        self.desk_open.iter().any(|row| row == id)
    }

    pub fn open_journal_entry(&mut self, page: &str, id: &str) {
        self.desk_tab = "journal".into();
        self.desk_journal = page.to_string();
        if !self.journal_open(id) {
            self.desk_open.push(id.to_string());
        }
    }

    pub fn toggle_journal_row(&mut self, id: &str) {
        if let Some(index) = self.desk_open.iter().position(|row| row == id) {
            self.desk_open.remove(index);
            return;
        }
        self.desk_open.push(id.to_string());
    }

    pub fn open_scenario_builder(&mut self) {
        if self.editor_dirty {
            self.editor_status =
                "Save your in-play changes before opening the Scenario Builder.".into();
            return;
        }
        if let Some(id) = self
            .desk
            .as_ref()
            .map(|desk| desk.scenario_id.clone())
            .filter(|id| !id.is_empty())
        {
            self.scenario = Some(id);
        }
        self.editor_open = false;
        self.open_board();
    }

    /// Play the scenario's beds. Separate from the asset-library preview.
    pub fn sync_scene_audio(&mut self) {
        let Some(state) = self.table_state.clone() else {
            self.hush_scene();
            return;
        };
        if scene_binding(&state) || crate::desk::campaign_ending(&state) == Some("You died") {
            self.hush_scene();
            return;
        }
        let loc = state
            .get("location")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let id = json_str(&loc, "id");
        let layers = scene_layers(&loc);
        let music = {
            let file = json_str(&loc, "music_file");
            if file.is_empty() {
                json_str(&loc, "music")
            } else {
                file
            }
        };
        let music_gain = loc
            .get("music_gain")
            .and_then(|v| v.as_f64())
            .unwrap_or(0.55) as f32;
        let mark = format!(
            "{id}|{}|{music}|{music_gain:.3}",
            layers
                .iter()
                .map(|(url, gain)| format!("{url}:{gain:.3}"))
                .collect::<Vec<_>>()
                .join(",")
        );
        let moved = !self.scene_place.is_empty() && !id.is_empty() && self.scene_place != id;
        // The in-play editor owns the beds until it closes. A table refresh must not
        // put the saved mix back over the sliders.
        if !self.scene_muted && !self.editor_open && mark != self.scene_mark {
            self.scene_mark = mark;
            let mut beds = layers;
            if !music.is_empty() {
                beds.push((music, music_gain));
            }
            self.apply_beds(&beds);
        }
        if moved {
            let steps = json_str(&loc, "footsteps");
            if !steps.is_empty() {
                self.play_oneshot(&steps, 0.72);
            }
        }
        if !id.is_empty() {
            self.scene_place = id;
        }
        self.sync_sfx(&state);
    }

    pub fn set_scene_beds(&mut self, mark: String, beds: Vec<(String, f32)>) {
        if self.scene_muted {
            return;
        }
        if mark == self.scene_mark {
            return;
        }
        self.scene_mark = mark;
        self.apply_beds(&beds);
    }

    /// Keep a player that is already on this file and only move its gain.
    /// A new file opens (faded in). A file that left the mix stops. The others keep playing.
    fn apply_beds(&mut self, beds: &[(String, f32)]) {
        let mut old = std::mem::take(&mut self.scene_beds);
        let mut next = Vec::new();
        for (source, gain) in beds {
            if source.is_empty() {
                continue;
            }
            let gain = gain.clamp(0.0, crate::audio::GAIN_MAX);
            if let Some(index) = old.iter().position(|bed| bed.source == *source) {
                let mut bed = old.remove(index);
                bed.fade_started = None;
                bed.target_gain = gain;
                self.ride(&mut bed, gain, true);
                next.push(bed);
            } else if let Some(player) = self.open_bed(source, 0.0, true) {
                // Start silent and rise — abrupt full-level beds on scenario load feel wrong.
                let mut bed = SceneBed {
                    source: source.clone(),
                    player,
                    boost: None,
                    target_gain: gain,
                    fade_from: 0.0,
                    fade_started: Some(web_time::Instant::now()),
                    fade_ms: SCENE_BED_FADE_IN_MS,
                };
                if gain > 1.0 {
                    if let Some(path) = self.local_audio(&bed.source) {
                        let span = crate::audio::LoopSpan::full()
                            .with_gain(gain)
                            .with_looping(true)
                            .with_fade_in(SCENE_BED_FADE_IN_S);
                        if let Ok(voice) = crate::voice::Voice::open(&path, span, 1.0, 1.0, 0.0) {
                            bed.player.pause();
                            bed.boost = Some(voice);
                            bed.fade_started = None;
                        }
                    }
                }
                next.push(bed);
            }
        }
        for bed in old {
            bed.player.pause();
        }
        self.scene_beds = next;
    }

    /// Ease new ambience/music beds up to their target gain. Returns true while fading.
    pub fn tick_scene_bed_fades(&mut self) -> bool {
        let mut busy = false;
        for bed in &mut self.scene_beds {
            let Some(started) = bed.fade_started else {
                continue;
            };
            if bed.boost.is_some() {
                // Voice beds carry their own fade_in envelope.
                bed.fade_started = None;
                continue;
            }
            let ms = bed.fade_ms.max(1) as f32;
            let t = (started.elapsed().as_millis() as f32 / ms).clamp(0.0, 1.0);
            let target = bed.target_gain.min(1.0);
            let gain = bed.fade_from + (target - bed.fade_from) * t;
            bed.player.set_volume(gain.clamp(0.0, 1.0));
            if t >= 1.0 {
                bed.fade_started = None;
                if bed.target_gain > 1.0 {
                    // Hand off to the boost path once the soft attack has finished.
                }
            } else {
                busy = true;
            }
        }
        busy
    }

    pub fn play_oneshot(&mut self, source: &str, gain: f32) {
        if self.scene_muted || source.is_empty() {
            return;
        }
        if let Some(player) = self.scene_shot.take() {
            player.pause();
        }
        self.scene_boost = None;
        self.scene_shot_source = source.to_string();
        let gain = gain.clamp(0.0, crate::audio::GAIN_MAX);
        if gain > 1.0 {
            if let Some(path) = self.local_audio(source) {
                let span = crate::audio::LoopSpan::full()
                    .with_gain(gain)
                    .with_looping(false);
                if let Ok(voice) = crate::voice::Voice::open(&path, span, 1.0, 1.0, 0.0) {
                    self.scene_boost = Some(voice);
                    return;
                }
            }
        }
        self.scene_shot = self.open_bed(source, gain.min(1.0), false);
    }

    /// Move the preview of this file without restarting it.
    pub fn tune_shot(&mut self, source: &str, gain: f32) {
        if source.is_empty() || self.scene_shot_source != source {
            return;
        }
        let gain = gain.clamp(0.0, crate::audio::GAIN_MAX);
        if let Some(voice) = &self.scene_boost {
            voice.retune(
                crate::audio::LoopSpan::full()
                    .with_gain(gain)
                    .with_looping(false),
                1.0,
                1.0,
            );
            return;
        }
        if gain > 1.0 {
            if let Some(player) = self.scene_shot.take() {
                let at = player.time();
                player.pause();
                if let Some(path) = self.local_audio(source) {
                    let span = crate::audio::LoopSpan::full()
                        .with_gain(gain)
                        .with_looping(false);
                    if let Ok(voice) = crate::voice::Voice::open(&path, span, 1.0, 1.0, at) {
                        self.scene_boost = Some(voice);
                        return;
                    }
                }
                player.set_volume(1.0);
                if !player.is_playing() {
                    player.play();
                }
                self.scene_shot = Some(player);
                return;
            }
        }
        if let Some(player) = &self.scene_shot {
            player.set_volume(gain.min(1.0));
        }
    }

    /// Keep a bed playing, and carry a gain the clip player cannot.
    fn ride(&self, bed: &mut SceneBed, gain: f32, looping: bool) {
        let gain = gain.clamp(0.0, crate::audio::GAIN_MAX);
        if gain <= 1.0 {
            if bed.boost.take().is_some() && !bed.player.is_playing() {
                bed.player.play();
            }
            if (bed.player.volume() - gain).abs() > 0.001 {
                bed.player.set_volume(gain);
            }
            return;
        }
        let span = crate::audio::LoopSpan::full()
            .with_gain(gain)
            .with_looping(looping);
        if let Some(voice) = &bed.boost {
            voice.retune(span, 1.0, 1.0);
            return;
        }
        let Some(path) = self.local_audio(&bed.source) else {
            bed.player.set_volume(1.0);
            return;
        };
        let at = bed.player.time();
        match crate::voice::Voice::open(&path, span, 1.0, 1.0, at) {
            Ok(voice) => {
                bed.player.pause();
                bed.boost = Some(voice);
            }
            Err(_) => bed.player.set_volume(1.0),
        }
    }

    fn hush_scene(&mut self) {
        self.stop_beds();
        self.scene_mark.clear();
        self.scene_shot_source.clear();
        self.scene_boost = None;
        if let Some(player) = self.scene_shot.take() {
            player.pause();
        }
        self.clear_dice_sfx();
    }

    fn clear_dice_sfx(&mut self) {
        for voice in self.dice_voices.drain(..) {
            voice.pause();
        }
        self.dice_sfx_due.clear();
        self.dice_tumble_at = None;
    }

    pub fn toggle_scene_mute(&mut self) {
        self.scene_muted = !self.scene_muted;
        if self.scene_muted {
            self.hush_scene();
        } else {
            // Resume the current mix without replaying footsteps from a previous place.
            self.scene_place.clear();
            self.sync_scene_audio();
        }
    }

    fn stop_beds(&mut self) {
        for bed in self.scene_beds.drain(..) {
            bed.player.pause();
        }
    }

    fn open_bed(&self, source: &str, gain: f32, looping: bool) -> Option<Player> {
        let player = if let Some(path) = self.local_audio(source) {
            Player::audio(path)
        } else {
            let url = self.remote_audio(source)?;
            let token = self
                .desk
                .as_ref()
                .map(|desk| desk.token().to_string())
                .unwrap_or_default();
            Player::request(url)
                .header("Cookie", format!("dm_token={token}"))
                .audio()
        };
        player.set_looping(looping);
        player.set_volume(gain.clamp(0.0, 1.0));
        player.play();
        Some(player)
    }

    fn local_audio(&self, source: &str) -> Option<std::path::PathBuf> {
        let name = audio_name(source)?;
        let id = self.desk.as_ref().map(|desk| desk.scenario_id.as_str())?;
        let file = self
            .scenarios
            .iter()
            .find(|scene| scene.id == id)?
            .file
            .as_str();
        let path = crate::audio::folder(file)?.join(name);
        path.is_file().then_some(path)
    }

    fn remote_audio(&self, source: &str) -> Option<String> {
        let source = source.trim();
        if source.starts_with("http://") || source.starts_with("https://") {
            return Some(source.to_string());
        }
        let port = self.desk.as_ref()?.port;
        let name = audio_name(source)?;
        Some(format!("http://127.0.0.1:{port}/audio/{name}"))
    }

    fn sync_sfx(&mut self, state: &serde_json::Value) {
        if self.play_gate_sfx(state) {
            return;
        }
        let Some(rows) = state.get("transcript").and_then(|value| value.as_array()) else {
            return;
        };
        for (index, row) in rows.iter().enumerate().rev() {
            let Some(sfx) = row.get("meta").and_then(|meta| meta.get("sfx")) else {
                continue;
            };
            if sfx.is_null() {
                continue;
            }
            let mark = format!("{}:{index}:{sfx}", json_str(state, "campaign_id"));
            if mark == self.scene_sfx {
                return;
            }
            self.scene_sfx = mark;
            let (file, gain) = sfx_ref(sfx);
            if !file.is_empty() {
                self.play_oneshot(&file, gain);
            }
            return;
        }
    }

    /// Prefer outcome-band cues from theater / incoming attacks, matching the browser desk.
    fn play_gate_sfx(&mut self, state: &serde_json::Value) -> bool {
        for key in ["last_theater", "last_incoming", "last_gate"] {
            let Some(gate) = state.get(key).filter(|value| value.is_object()) else {
                continue;
            };
            let event = gate
                .get("event_id")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| gate.to_string());
            if event.is_empty() {
                continue;
            }
            let outcome = json_str(gate, "outcome");
            let mark = format!(
                "{}:gate:{key}:{event}:{outcome}",
                json_str(state, "campaign_id")
            );
            if mark == self.scene_sfx {
                return true;
            }
            let band = gate.get("band_sfx").filter(|value| value.is_object());
            let chosen = match outcome.as_str() {
                "success" | "crit" => band.and_then(|map| map.get("success")),
                "partial" => band.and_then(|map| map.get("partial")),
                _ => band.and_then(|map| map.get("fail")),
            }
            .or_else(|| gate.get("sfx"));
            let Some(sfx) = chosen.filter(|value| !value.is_null()) else {
                continue;
            };
            self.scene_sfx = mark;
            let (file, gain) = sfx_ref(sfx);
            if !file.is_empty() {
                self.play_oneshot(&file, gain);
            }
            return true;
        }
        false
    }

    pub fn refresh_desk(&mut self) -> bool {
        let Some(desk) = self.desk.as_ref() else {
            return false;
        };
        let port = desk.port;
        let token = desk.token().to_string();
        crate::table::kick(port, &token, self.desk_face == DeskFace::Gm, None)
    }

    /// Puts a line in the composer. Family chips suggest speech; they do not fire a check.
    pub fn desk_prompt(&mut self, text: &str) {
        self.desk_line = TextEdit::new(text);
    }

    pub fn toggle_recording(&mut self) {
        if self.desk_recording.is_some() {
            self.finish_recording();
            return;
        }
        if self.desk_transcription.is_some() {
            return;
        }
        let Some(desk) = self.desk.as_ref() else {
            return;
        };
        let Some(campaign) = self
            .table_state
            .as_ref()
            .and_then(|state| state.get("campaign_id"))
            .cloned()
        else {
            return;
        };
        match crate::recording::Recording::start() {
            Ok(recording) => {
                self.desk_recording = Some((desk.port, campaign, recording));
                self.desk_voice_note =
                    "Listening… click the mic or press ⇧⌘D again when done. Esc cancels.".into();
            }
            Err(error) => self.desk_voice_note = error,
        }
    }

    pub fn cancel_recording(&mut self) {
        self.desk_recording = None;
        self.desk_voice_note.clear();
    }

    fn recording_at(&self, port: u16, campaign: &serde_json::Value) -> bool {
        self.surface == Surface::Desk
            && !self.editor_open
            && self.desk.as_ref().is_some_and(|desk| desk.port == port)
            && self.table_state.as_ref().is_some_and(|state| {
                state.get("campaign_id") == Some(campaign)
                    && state.get("seated") != Some(&serde_json::Value::Bool(false))
                    && crate::desk::campaign_ending(state).is_none()
            })
    }

    fn finish_recording(&mut self) {
        let Some((port, campaign, recording)) = self.desk_recording.take() else {
            return;
        };
        if !self.recording_at(port, &campaign) {
            self.cancel_recording();
            return;
        }
        let token = self.desk.as_ref().unwrap().token().to_string();
        match recording.stop() {
            Ok(wav) => {
                let (send, receive) = std::sync::mpsc::channel();
                crate::net::background(move || {
                    let _ = send.send(crate::table::transcribe_audio(
                        port,
                        &token,
                        "audio/wav",
                        &wav,
                    ));
                });
                self.desk_transcription = Some((port, campaign, self.desk_face, receive));
                self.desk_voice_note = "Transcribing…".into();
            }
            Err(error) => self.desk_voice_note = error,
        }
    }

    pub fn poll_recording(&mut self) -> bool {
        let Some((port, campaign, recording)) = self.desk_recording.as_ref() else {
            return false;
        };
        if !self.recording_at(*port, campaign) {
            self.cancel_recording();
            true
        } else if recording.finished() {
            // Auto-finish like a dictate session that hit the limit.
            self.finish_recording();
            true
        } else {
            false
        }
    }

    pub fn take_transcription(&mut self) -> bool {
        let Some((port, campaign, face, receive)) = self.desk_transcription.as_ref() else {
            return false;
        };
        let result = match receive.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("Transcription stopped unexpectedly.".into())
            }
        };
        let still_here = self.desk_face == *face && self.recording_at(*port, campaign);
        self.desk_transcription = None;
        if !still_here {
            self.desk_voice_note.clear();
            return true;
        }
        match result {
            Ok(text) => {
                let draft = self.desk_line.text.trim_end();
                // Dictate appends with a space, not a hard line break.
                self.desk_line = TextEdit::new(&if draft.is_empty() {
                    text
                } else {
                    format!("{draft} {text}")
                });
                self.desk_voice_note.clear();
            }
            Err(error) => self.desk_voice_note = error,
        }
        true
    }

    /// One GM power on the live table (`/api/gm/act`). The reply refreshes state and world.
    pub fn gm_act(&mut self, body: serde_json::Value) {
        self.desk_act("/api/gm/act", body);
    }

    pub fn gm_pick(&mut self, kind: &str, id: &str) {
        self.gm.pick = Some((kind.to_string(), id.to_string()));
        self.gm.amount = TextEdit::new("1");
        self.gm.condition = TextEdit::new("");
        self.inspector.set_open(true);
    }

    pub fn gm_stage(&mut self, stage: &str) {
        self.gm.stage = stage.to_string();
        self.gm.measure = None;
        self.gm.measured = None;
    }

    pub fn gm_toggle_section(&mut self, id: &str) {
        if !self.gm.closed.remove(id) {
            self.gm.closed.insert(id.to_string());
        }
    }

    /// The amount typed in the inspector, at least 1.
    pub fn gm_amount(&self) -> i64 {
        self.gm
            .amount
            .text
            .trim()
            .parse::<i64>()
            .unwrap_or(1)
            .max(1)
    }

    pub fn gm_open_note(&mut self, id: Option<&str>) {
        let found = id.and_then(|id| {
            self.gm_world
                .as_ref()
                .and_then(|world| world.pointer("/desk/notes"))
                .and_then(serde_json::Value::as_array)
                .and_then(|notes| {
                    notes
                        .iter()
                        .find(|note| note.get("id").and_then(serde_json::Value::as_str) == Some(id))
                })
                .cloned()
        });
        let text = |key: &str| {
            found
                .as_ref()
                .and_then(|note| note.get(key))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        self.gm.note = Some(id.unwrap_or("").to_string());
        self.gm.note_title = TextEdit::new(&text("title"));
        self.gm.note_body = TextEdit::new(&text("body"));
        self.gm.stage = "notes".into();
    }

    pub fn gm_save_note(&mut self) {
        let id = self.gm.note.clone().unwrap_or_default();
        let body = serde_json::json!({
            "op": "note_save",
            "id": id,
            "title": self.gm.note_title.text.trim(),
            "body": self.gm.note_body.text,
        });
        self.gm_act(body);
        if id.is_empty() {
            self.gm.note = None;
        }
    }

    pub fn gm_edit_table(&mut self, id: Option<&str>) {
        let found = id.and_then(|id| {
            self.gm_world
                .as_ref()
                .and_then(|world| world.get("tables"))
                .and_then(serde_json::Value::as_array)
                .and_then(|tables| {
                    tables.iter().find(|table| {
                        table.get("id").and_then(serde_json::Value::as_str) == Some(id)
                    })
                })
                .cloned()
        });
        let name = found
            .as_ref()
            .and_then(|t| t.get("name"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let rows: Vec<String> = found
            .as_ref()
            .and_then(|t| t.get("rows"))
            .and_then(serde_json::Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        self.gm.table_edit = Some(id.unwrap_or("").to_string());
        self.gm.table_name = TextEdit::new(name);
        self.gm.table_rows = TextEdit::new(&rows.join("\n"));
    }

    pub fn gm_save_table(&mut self) {
        let rows: Vec<String> = self
            .gm
            .table_rows
            .text
            .lines()
            .map(str::trim)
            .filter(|row| !row.is_empty())
            .map(str::to_owned)
            .collect();
        let body = serde_json::json!({
            "op": "table_save",
            "id": self.gm.table_edit.clone().unwrap_or_default(),
            "name": self.gm.table_name.text.trim(),
            "rows": rows,
        });
        self.gm_act(body);
        self.gm.table_edit = None;
    }

    pub fn gm_roll(&mut self, formula: &str) {
        let body = serde_json::json!({
            "op": "roll",
            "formula": formula,
            "label": formula,
            "public": self.gm.public_roll,
        });
        self.gm_act(body);
    }

    pub fn desk_act(&mut self, path: &str, body: serde_json::Value) {
        let Some(desk) = self.desk.as_ref() else {
            return;
        };
        crate::table::kick(
            desk.port,
            desk.token(),
            self.desk_face == DeskFace::Gm,
            Some((path.to_string(), body)),
        );
    }

    pub fn seed_forge(&mut self) {
        // Always match the live die_count / die_sides, even when vitals were
        // already seeded — a rules save can reopen Bind with a new shape.
        self.ensure_forge_slots();
        if self.forge_seeded {
            return;
        }
        let Some(state) = self.table_state.as_ref() else {
            return;
        };
        let budget = state
            .get("pc")
            .and_then(|pc| pc.get("vitals_budget"))
            .and_then(|value| value.as_i64())
            .unwrap_or(25) as i32;
        let hp = state
            .get("pc")
            .and_then(|pc| pc.get("hp"))
            .and_then(|value| value.as_i64())
            .unwrap_or(15) as i32;
        let sanity = state
            .get("pc")
            .and_then(|pc| pc.get("sanity"))
            .and_then(|value| value.as_i64())
            .unwrap_or(10) as i32;
        if budget > 1 && hp >= 1 && sanity >= 1 && hp + sanity == budget {
            self.forge_hp = hp;
            self.forge_sanity = sanity;
        } else if budget > 1 {
            self.forge_hp = (budget - 1).min(15).max(1);
            self.forge_sanity = budget - self.forge_hp;
        }
        self.ensure_forge_slots();
        self.forge_seeded = true;
    }

    pub fn set_vital_hp(&mut self, hp: f32) {
        let budget = self
            .table_state
            .as_ref()
            .and_then(|state| state.get("pc"))
            .and_then(|pc| pc.get("vitals_budget"))
            .and_then(|value| value.as_i64())
            .unwrap_or(25) as i32;
        let budget = budget.max(2);
        let hp = (hp.round() as i32).clamp(1, budget - 1);
        self.forge_hp = hp;
        self.forge_sanity = budget - hp;
    }

    pub fn set_vital_sanity(&mut self, sanity: f32) {
        let budget = self
            .table_state
            .as_ref()
            .and_then(|state| state.get("pc"))
            .and_then(|pc| pc.get("vitals_budget"))
            .and_then(|value| value.as_i64())
            .unwrap_or(25) as i32;
        let budget = budget.max(2);
        let sanity = (sanity.round() as i32).clamp(1, budget - 1);
        self.forge_sanity = sanity;
        self.forge_hp = budget - sanity;
    }

    /// Die count, faces per die, icon slots per face, and point budget from the live book.
    pub fn forge_shape(&self) -> (usize, usize, usize, i32) {
        let book = crate::desk::rules_book_for(self);
        let int = |key: &str, fallback: i64| {
            book.and_then(|book| book.mechanics.get(key))
                .and_then(|value| value.as_i64().or_else(|| value.as_f64().map(|n| n as i64)))
                .unwrap_or(fallback)
                .max(1) as usize
        };
        let budget = book
            .and_then(|book| book.mechanics.get("point_budget"))
            .and_then(|value| value.as_i64().or_else(|| value.as_f64().map(|n| n as i64)))
            .unwrap_or(10)
            .max(0) as i32;
        let die_count = int("die_count", 2);
        let die_sides = int("die_sides", 6);
        let face_cap = int("face_cap", 3);
        (die_count, die_sides, face_cap, budget)
    }

    pub fn forge_attrs(&self) -> Vec<String> {
        let book = crate::desk::rules_book_for(self);
        let mut attrs = book
            .and_then(|book| book.mechanics.get("attributes"))
            .and_then(|value| value.as_array())
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row.as_str().map(str::to_owned))
                    .filter(|name| !name.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if attrs.is_empty() {
            attrs = vec![
                "Brawn".into(),
                "Finesse".into(),
                "Vision".into(),
                "Insight".into(),
            ];
        }
        attrs
    }

    pub fn ensure_forge_slots(&mut self) {
        let (dies, sides, slots, _) = self.forge_shape();
        let need = dies * sides * slots;
        if self.forge_slots.len() != need {
            self.forge_slots.resize(need, String::new());
        }
    }

    pub fn select_forge_face(&mut self, die: usize, face: usize) {
        self.ensure_forge_slots();
        self.forge_die = die;
        self.forge_face = face;
    }

    fn forge_face_span(&self) -> (usize, usize, usize) {
        let (_dies, sides, slots, _) = self.forge_shape();
        let start = self.forge_die * sides * slots + self.forge_face * slots;
        (start, slots, slots)
    }

    pub fn forge_face_count(&self, attribute: &str) -> i64 {
        let (start, slots, _) = self.forge_face_span();
        self.forge_slots
            .iter()
            .skip(start)
            .take(slots)
            .filter(|slot| slot.as_str() == attribute)
            .count() as i64
    }

    pub fn forge_face_sum(&self) -> i64 {
        let (start, slots, _) = self.forge_face_span();
        self.forge_slots
            .iter()
            .skip(start)
            .take(slots)
            .filter(|slot| !slot.is_empty())
            .count() as i64
    }

    /// Set one attribute on the selected face. The count stays positive, and
    /// the face sum stays within the authored cap.
    pub fn set_forge_face_count(&mut self, attribute: &str, count: i64) {
        self.ensure_forge_slots();
        let (_dies, sides, cap, _) = self.forge_shape();
        let cap = cap as i64;
        if count < 0 {
            self.status = "A face count is zero or a positive number.".into();
            return;
        }
        let current = self.forge_face_count(attribute);
        if count == current {
            return;
        }
        let next_sum = self.forge_face_sum() - current + count;
        if next_sum > cap {
            self.status = format!("A face may hold at most {cap} points.");
            return;
        }
        let start = self.forge_die * sides * cap as usize + self.forge_face * cap as usize;
        let mut kept: Vec<String> = self
            .forge_slots
            .iter()
            .skip(start)
            .take(cap as usize)
            .filter(|slot| !slot.is_empty() && slot.as_str() != attribute)
            .cloned()
            .collect();
        for _ in 0..count {
            kept.push(attribute.to_string());
        }
        while kept.len() < cap as usize {
            kept.push(String::new());
        }
        for (offset, value) in kept.into_iter().take(cap as usize).enumerate() {
            if start + offset < self.forge_slots.len() {
                self.forge_slots[start + offset] = value;
            }
        }
        self.status.clear();
    }

    pub fn forge_points(&self) -> i32 {
        self.forge_slots
            .iter()
            .filter(|slot| !slot.is_empty())
            .count() as i32
    }

    /// Kick the pool roll: layered dice hits + tumble now, request next.
    pub fn begin_dice_roll(&mut self) {
        self.start_dice_tumble_n(self.pool_die_count(), crate::desk::DiceSfxKind::Pool);
        self.desk_act("/api/round", serde_json::json!({}));
    }

    fn start_dice_tumble(&mut self) {
        self.start_dice_tumble_n(self.pool_die_count(), crate::desk::DiceSfxKind::Pool);
    }

    fn start_dice_tumble_n(&mut self, count: usize, kind: crate::desk::DiceSfxKind) {
        let at = web_time::Instant::now();
        let until = at + std::time::Duration::from_millis(crate::desk::DICE_ROLL_MS);
        self.dice_sfx_kind = kind;
        self.dice_sfx_count = match kind {
            crate::desk::DiceSfxKind::Pool => count.clamp(1, 4),
            // Action / enemy / omen = 1; boss attacks = 2× d20. Never the pool cascade.
            crate::desk::DiceSfxKind::D20 => count.clamp(1, 2),
            crate::desk::DiceSfxKind::Hits => count.clamp(1, 12),
        };
        // Separate animation clocks — theater must not spin the pool well.
        self.dice_tumble_at = Some(at);
        match kind {
            crate::desk::DiceSfxKind::Pool => self.dice_until = Some(until),
            crate::desk::DiceSfxKind::D20 | crate::desk::DiceSfxKind::Hits => {
                self.theater_dice_until = Some(until)
            }
        }
        self.queue_dice_sfx();
    }

    /// Theater d20 / hits pool: tumble on the theater clock with the matching voice.
    pub fn ensure_theater_tumble(&mut self) {
        let Some((key, count)) = crate::desk::pending_theater_roll(self) else {
            return;
        };
        if self.theater_dice_mark.as_deref() == Some(key.as_str()) {
            return;
        }
        self.theater_dice_mark = Some(key);
        self.start_dice_tumble_n(count, crate::desk::pending_theater_sfx_kind(self));
    }

    fn dice_roll_takes(&self) -> Vec<String> {
        // 4×4 bank of single-die one-shots. Concurrent layers = die count on the table.
        const TAKES: &[&str] = &[
            "sfx-dice-01.mp3",
            "sfx-dice-02.mp3",
            "sfx-dice-03.mp3",
            "sfx-dice-04.mp3",
            "sfx-dice-05.mp3",
            "sfx-dice-06.mp3",
            "sfx-dice-07.mp3",
            "sfx-dice-08.mp3",
            "sfx-dice-09.mp3",
            "sfx-dice-10.mp3",
            "sfx-dice-11.mp3",
            "sfx-dice-12.mp3",
            "sfx-dice-13.mp3",
            "sfx-dice-14.mp3",
            "sfx-dice-15.mp3",
            "sfx-dice-16.mp3",
        ];
        TAKES
            .iter()
            .filter(|name| self.local_audio(name).is_some())
            .map(|name| (*name).to_string())
            .collect()
    }

    fn pool_die_count(&self) -> usize {
        self.table_state
            .as_ref()
            .and_then(|state| state.get("pc"))
            .and_then(|pc| pc.get("dice"))
            .and_then(|dice| dice.as_array())
            .map(|dice| dice.len())
            .or_else(|| {
                self.table_state
                    .as_ref()
                    .and_then(|state| state.get("last_shown"))
                    .and_then(|shown| shown.as_array())
                    .map(|shown| shown.len())
            })
            .unwrap_or(4)
            .clamp(1, 4)
    }

    /// One Voice per hit on the shared tumble clock. Pool rattles; d20 hits once (or twice for boss).
    fn queue_dice_sfx(&mut self) {
        if self.scene_muted {
            return;
        }
        self.prune_dice_voices();
        let takes = self.dice_roll_takes();
        if takes.is_empty() {
            return;
        }
        let kind = self.dice_sfx_kind;
        let count = match kind {
            crate::desk::DiceSfxKind::Pool => self.dice_sfx_count.clamp(1, 4),
            crate::desk::DiceSfxKind::D20 => self.dice_sfx_count.clamp(1, 2),
            crate::desk::DiceSfxKind::Hits => self.dice_sfx_count.clamp(1, 12),
        };
        let start = self.dice_tumble_at.unwrap_or_else(web_time::Instant::now);
        self.dice_sfx_due.clear();
        for index in 0..count {
            for (delay_ms, gain) in crate::desk::dice_hit_schedule(index, kind) {
                let (pick_u, _) = crate::audio::roll();
                let pick_u = (pick_u + index as f32 * 0.23 + gain * 0.17) % 1.0;
                let take = crate::audio::pick_take(&takes, &self.last_dice_take, pick_u)
                    .unwrap_or_else(|| takes[index % takes.len()].clone());
                self.last_dice_take = take.clone();
                self.dice_sfx_due.push((
                    start + std::time::Duration::from_millis(delay_ms),
                    take,
                    gain,
                ));
            }
        }
        self.tick_dice_sfx();
    }

    pub fn tick_dice_sfx(&mut self) -> bool {
        self.prune_dice_voices();
        let now = web_time::Instant::now();
        let sfx_until = match self.dice_sfx_kind {
            crate::desk::DiceSfxKind::Pool => self.dice_until,
            crate::desk::DiceSfxKind::D20 | crate::desk::DiceSfxKind::Hits => {
                self.theater_dice_until
            }
        };
        if sfx_until.is_some_and(|until| now >= until) {
            self.dice_tumble_at = None;
        }
        if self.dice_sfx_due.is_empty() {
            return !self.dice_voices.is_empty();
        }
        let mut waiting = Vec::new();
        let due: Vec<(String, f32)> = self
            .dice_sfx_due
            .drain(..)
            .filter_map(|(at, take, gain)| {
                if at <= now {
                    Some((take, gain))
                } else {
                    waiting.push((at, take, gain));
                    None
                }
            })
            .collect();
        self.dice_sfx_due = waiting;
        for (take, gain) in due {
            self.play_dice_layer(&take, gain);
        }
        !self.dice_sfx_due.is_empty() || !self.dice_voices.is_empty()
    }

    fn prune_dice_voices(&mut self) {
        self.dice_voices.retain(|voice| {
            if voice.ended() {
                voice.pause();
                false
            } else {
                true
            }
        });
    }

    fn play_dice_layer(&mut self, source: &str, gain_scale: f32) {
        if self.scene_muted || source.is_empty() {
            return;
        }
        let Some(path) = self.local_audio(source) else {
            return;
        };
        let mut span = crate::audio::read_span(&path).with_looping(false);
        match self.dice_sfx_kind {
            // Pool / hits sidecars: bright small-die rattle.
            crate::desk::DiceSfxKind::Pool | crate::desk::DiceSfxKind::Hits => {
                if (span.pitch_max - span.pitch_min).abs() < 0.01 {
                    span = span.with_pitch_min(-2.5).with_pitch_max(3.5);
                }
                if (span.volume_max - span.volume_min).abs() < 0.01 {
                    span = span.with_volume_min(0.62).with_volume_max(1.0);
                }
            }
            // D20: same takes, pitched down into a heavier single-die hit.
            crate::desk::DiceSfxKind::D20 => {
                span = span
                    .with_pitch_min(-11.0)
                    .with_pitch_max(-4.0)
                    .with_volume_min(0.78)
                    .with_volume_max(1.0);
            }
        }
        let (pitch_u, volume_u) = crate::audio::roll();
        let (rate, level) = crate::audio::vary(span, pitch_u, volume_u);
        let level = (level * gain_scale.clamp(0.05, 1.0)).clamp(0.0, 1.0);
        if let Ok(voice) = crate::voice::Voice::open(&path, span, level, rate, 0.0) {
            self.dice_voices.push(voice);
        }
    }

    pub fn bind_dice(&mut self, skip: bool) {
        let hp = self.forge_hp;
        let sanity = self.forge_sanity;
        if skip {
            self.desk_act(
                "/api/character",
                serde_json::json!({ "skip": true, "hp": hp, "sanity": sanity }),
            );
            return;
        }
        self.ensure_forge_slots();
        let (dies, sides, slots, budget) = self.forge_shape();
        if self.forge_points() != budget {
            self.status = format!(
                "Face points must total {}, not {}.",
                budget,
                self.forge_points()
            );
            return;
        }
        let names = [
            "iron", "glass", "bone", "ash", "ember", "slate", "oak", "steel",
        ];
        let mut dice = Vec::new();
        let stride = sides * slots;
        for die in 0..dies {
            let mut faces = Vec::new();
            for face in 0..sides {
                let mut marks = serde_json::Map::new();
                for slot in 0..slots {
                    let index = die * stride + face * slots + slot;
                    let attr = self
                        .forge_slots
                        .get(index)
                        .map(String::as_str)
                        .unwrap_or("");
                    if attr.is_empty() {
                        continue;
                    }
                    let next = marks
                        .get(attr)
                        .and_then(serde_json::Value::as_i64)
                        .unwrap_or(0)
                        + 1;
                    marks.insert(attr.to_owned(), serde_json::json!(next));
                }
                if marks.is_empty() {
                    faces.push(serde_json::json!("blank"));
                } else {
                    faces.push(serde_json::Value::Object(marks));
                }
            }
            let id = names.get(die).copied().unwrap_or("die");
            let id = if die < names.len() {
                id.to_string()
            } else {
                format!("die{}", die + 1)
            };
            dice.push(serde_json::json!({ "id": id, "faces": faces }));
        }
        self.desk_act(
            "/api/character",
            serde_json::json!({ "dice": dice, "hp": hp, "sanity": sanity }),
        );
    }

    pub fn say_line(&mut self) {
        let text = self.desk_line.text.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.desk_line = TextEdit::new("");
        self.desk_act("/api/turn", serde_json::json!({ "text": text }));
    }

    pub fn reset_desk_campaign(&mut self) {
        if self.desk_reset_confirm {
            self.desk_reset_confirm = false;
            self.desk_act("/api/reset", serde_json::json!({}));
        } else {
            self.desk_reset_confirm = true;
        }
    }

    pub fn take_desk_note(&mut self) -> bool {
        match crate::table::take_note() {
            Some(note) => {
                if let Some(state) = note.state {
                    if self
                        .table_state
                        .as_ref()
                        .and_then(|old| old.pointer("/pc/pending_attack"))
                        != state.pointer("/pc/pending_attack")
                        || self
                            .table_state
                            .as_ref()
                            .and_then(|old| old.pointer("/last_incoming/event_id"))
                            != state.pointer("/last_incoming/event_id")
                    {
                        self.desk_reaction = None;
                    }
                    if self
                        .table_state
                        .as_ref()
                        .and_then(|old| old.get("campaign_id"))
                        != state.get("campaign_id")
                    {
                        self.desk_terminal_dismissed = false;
                        self.desk_reset_confirm = false;
                        self.desk_theater_seen = [None, None];
                        self.theater_dice_mark = None;
                        self.theater_dice_until = None;
                        self.desk_ability = None;
                        self.forge_seeded = false;
                        self.rail_pulse.clear();
                        self.rail_ack.clear();
                        self.rail_snap = None;
                    }
                    let mark = dice_mark_of(&state);
                    if !mark.is_empty() && mark != self.dice_mark {
                        let already_tumbling = self
                            .dice_until
                            .is_some_and(|until| web_time::Instant::now() < until);
                        self.dice_mark = mark;
                        // Roll button starts the tumble immediately; a late
                        // reply only refreshes faces unless nothing is spinning.
                        if !already_tumbling {
                            self.start_dice_tumble();
                        }
                    }
                    self.table_state = Some(state);
                    crate::desk::sync_rail_notices(self);
                    crate::chargen::sync(self);
                    self.seed_forge();
                    if crate::desk::creating(self) {
                        self.inspector.set_open(true);
                    }
                    self.sync_scene_audio();
                }
                if let Some(world) = note.gm {
                    if self
                        .gm_world
                        .as_ref()
                        .and_then(|old| old.get("campaign_id"))
                        != world.get("campaign_id")
                    {
                        self.gm.pick = None;
                        self.gm.note = None;
                        self.gm.battle_at.clear();
                        self.gm.battle_token = None;
                    }
                    self.gm_world = Some(world);
                }
                if let Some(message) = note.message.filter(|_| self.desk_face == DeskFace::Gm) {
                    self.show_flash(message);
                }
                if let Some(err) = note.error {
                    self.status = err;
                }
                true
            }
            None => false,
        }
    }

    pub fn add_from_shelf(&mut self, id: &str) {
        match id {
            "vestry-lamp" => {
                if self.scenarios.iter().any(|scene| scene.id == "vestry-lamp") {
                    self.status = "Already added.".into();
                    return;
                }
                self.scenarios.push(vestry_lamp());
                self.status = "Added Vestry Lamp.".into();
            }
            "card-struggle" => {
                if self.books.iter().any(|book| book.id == "card-struggle") {
                    self.status = "Already added.".into();
                    return;
                }
                self.engine_drafts.remove(id);
                self.books.push(card_struggle());
                self.status = "Added Card struggle.".into();
            }
            _ => self.status = "Not on the shelf.".into(),
        }
    }

    /// Shop shelf: catalog scenarios. Your own work reaches the Shop through review
    /// and shows under Community; until then it stays in Your Stuff.
    pub fn in_shop_scenario(&self, scene: &Scenario) -> bool {
        !scene.file.is_empty() && scene.built_in
    }

    /// Shop › Scenarios pick: an unbought offer goes to `shop_pick`; anything owned opens as the scenario.
    pub fn pick_shop_scenario(&mut self, id: &str) {
        let unbought =
            shop_offer_scenario(id).is_some() && !self.scenarios.iter().any(|scene| scene.id == id);
        self.platform.store.pick = None;
        if unbought {
            self.shop_pick = Some(id.to_string());
            return;
        }
        self.shop_pick = None;
        self.pick_scenario(id);
    }

    /// Shop shelf: catalog rule sets.
    pub fn in_shop_ruleset(&self, book: &Book) -> bool {
        book.id != "card-struggle" && book.built_in
    }

    pub fn pick_scenario(&mut self, id: &str) {
        self.scenario = Some(id.to_string());
        self.selection = Selection::Scenario(id.to_string());
        self.enter_surface(Surface::Library);
        self.load_fields();
    }

    /// Select a scenario without leaving the page you are on.
    pub fn choose_scenario(&mut self, id: &str) {
        self.scenario = Some(id.to_string());
        self.table.scenario = Some(id.to_string());
        self.selection = Selection::Scenario(id.to_string());
        self.load_fields();
    }

    /// Open one of the scenarios on this machine, including ones already written.
    pub fn open_scenario_board(&mut self, id: &str) {
        if !self.scenarios.iter().any(|scene| scene.id == id) {
            self.status = "Scenario not found.".into();
            return;
        }
        if self.dirty && self.scenario.as_deref().is_some_and(|open| open != id) {
            if self.confirm_leave.as_deref() != Some(id) {
                let title = self
                    .open_scenario()
                    .map(|scene| scene.title.clone())
                    .unwrap_or_default();
                self.confirm_leave = Some(id.to_string());
                self.status = format!(
                    "{title} has unsaved changes. Save first, or open it again to discard them."
                );
                return;
            }
            self.discard_open_scenario();
        }
        self.confirm_leave = None;
        self.scenario = Some(id.to_string());
        self.table.scenario = Some(id.to_string());
        self.focus.clear();
        self.open_board();
    }

    /// Unsaved work anywhere: Board or Rules fields, the live editor, or an engine draft.
    pub fn has_unsaved(&self) -> bool {
        self.dirty || self.editor_dirty || self.engine_draft().is_some_and(|draft| draft.dirty())
    }

    /// Throw away unsaved Board edits by reading the open scenario back from disk.
    fn discard_open_scenario(&mut self) {
        self.dirty = false;
        let Some(open) = self.open_scenario() else {
            return;
        };
        if open.file.is_empty() || cfg!(test) {
            return;
        }
        let path = crate::hold::scenarios_dir().join(&open.file);
        let Some(mut fresh) = crate::catalog::read_scenario(&path) else {
            return;
        };
        let id = open.id.clone();
        if let Some(scene) = self.scenarios.iter_mut().find(|scene| scene.id == id) {
            fresh.built_in = scene.built_in;
            *scene = fresh;
        }
    }

    pub fn open_board(&mut self) {
        self.focus.clear();
        self.stuff_open = true;
        let Some(id) = self.scenario.clone() else {
            self.status = "Pick a scenario first.".into();
            return;
        };
        let starting = self
            .scenarios
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.starting.clone())
            .unwrap_or_default();
        self.enter_surface(Surface::Board);
        self.apply_stats_inspector_chrome(Section::Locations);
        self.section = Section::Locations;
        self.selection = if starting.is_empty() {
            Selection::None
        } else {
            Selection::Place(starting)
        };
        self.load_fields();
    }

    pub fn set_section(&mut self, index: usize) {
        let next = Section::from_index(index);
        self.apply_stats_inspector_chrome(next);
        self.section = next;
        self.select_first_in_section();
    }

    fn apply_stats_inspector_chrome(&mut self, next: Section) {
        let was_stats = self.section == Section::Stats;
        let now_stats = next == Section::Stats;
        if !was_stats && now_stats {
            self.stats_inspector_was_open = self.inspector.is_open();
            self.inspector.set_open(false);
        } else if was_stats && !now_stats {
            self.stats_jobs.cancel_read();
            self.inspector.set_open(self.stats_inspector_was_open);
        }
    }

    /// Board RHSP is hidden for the entire Stats section (dashboard + detail).
    pub fn shows_board_inspector(&self) -> bool {
        !(self.surface == Surface::Board && self.section == Section::Stats)
    }

    pub fn select_stats_overview(&mut self) {
        self.apply_stats_inspector_chrome(Section::Stats);
        self.section = Section::Stats;
        self.selection = Selection::StatsOverview;
        crate::stats::refresh_focus(self);
        self.load_fields();
    }

    pub fn focus_stats_campaign(&mut self, id: &str) {
        self.apply_stats_inspector_chrome(Section::Stats);
        self.section = Section::Stats;
        self.selection = Selection::StatsOverview;
        if self.stats_focus_campaign.as_deref() == Some(id) {
            self.stats_focus_campaign = None;
        } else {
            self.stats_focus_campaign = Some(id.to_string());
        }
        crate::stats::refresh_focus(self);
        self.load_fields();
    }

    pub fn clear_stats_focus(&mut self) {
        self.stats_focus_campaign = None;
        self.selection = Selection::StatsOverview;
        crate::stats::refresh_focus(self);
        self.load_fields();
    }

    pub fn select_playthrough(&mut self, id: &str) {
        self.apply_stats_inspector_chrome(Section::Stats);
        self.section = Section::Stats;
        self.selection = Selection::Playthrough(id.to_string());
        self.stats_focus_campaign = Some(id.to_string());
        crate::stats::refresh_dossier(self, id);
        self.load_fields();
    }

    pub fn edit_scenario(&mut self) {
        let Some(id) = self.scenario.clone() else {
            return;
        };
        self.selection = Selection::Scenario(id);
        self.load_fields();
    }

    pub fn select_place(&mut self, id: &str) {
        if self.board_try_complete_connect(id) {
            return;
        }
        self.focus_stack.clear();
        self.focus.clear();
        self.graph_edge = None;
        self.selection = Selection::Place(id.to_string());
        self.section = Section::Locations;
        // A new place opens on Basics. The tab is session state, so a field reload would keep it.
        self.drafts.remove("@inspector.tab");
        self.load_fields();
        self.pan_selection_into_view();
    }

    /// Open one location so its doors, features, people, and items are the board.
    pub fn select_place_here(&mut self, id: &str) {
        if self.board_try_complete_connect(id) {
            return;
        }
        self.selection = Selection::Place(id.to_string());
        self.section = Section::Locations;
        self.load_fields();
        self.pan_selection_into_view();
    }

    pub fn enter_place(&mut self, id: &str) {
        if self.board_try_complete_connect(id) {
            return;
        }
        if self.focus != id {
            if !self.focus.is_empty() {
                if self.focus_stack.last().map(String::as_str) != Some(self.focus.as_str()) {
                    self.focus_stack.push(self.focus.clone());
                }
            }
            self.focus_stack.retain(|row| row != id);
            self.focus_stack.push(id.to_string());
        }
        self.focus = id.to_string();
        self.graph_edge = None;
        self.board_connect = None;
        self.selection = Selection::Place(id.to_string());
        self.section = Section::Locations;
        self.graph_fit_for.clear();
        self.load_fields();
    }

    pub fn show_map(&mut self) {
        self.focus.clear();
        self.focus_stack.clear();
        self.graph_edge = None;
        self.board_connect = None;
        self.board_reverse = None;
        self.graph_fit_for.clear();
    }

    pub fn open_board_menu(&mut self, kind: BoardMenuKind, at: PointerPress) {
        self.board_view_menu = false;
        self.board_menu = Some(BoardMenu { kind, at });
    }

    pub fn close_board_menus(&mut self) {
        self.board_menu = None;
        self.board_view_menu = false;
    }

    /// Escape / overview: cancel gesture, then pop focus, then clear selection.
    pub fn board_escape(&mut self) -> bool {
        if self.board_menu.is_some() || self.board_view_menu {
            self.close_board_menus();
            return true;
        }
        if self.board_connect.take().is_some() {
            self.board_reverse = None;
            return true;
        }
        if self.board_draft.take().is_some() {
            return true;
        }
        if self.board_reverse.take().is_some() {
            return true;
        }
        if self.graph_edge.take().is_some() {
            return true;
        }
        if !self.focus_stack.is_empty() || !self.focus.is_empty() {
            self.focus_stack.pop();
            if let Some(prev) = self.focus_stack.last().cloned() {
                self.focus = prev;
                self.selection = Selection::Place(self.focus.clone());
                self.graph_fit_for.clear();
                self.load_fields();
            } else {
                self.show_map();
            }
            return true;
        }
        if !matches!(self.selection, Selection::None | Selection::Scenario(_)) {
            self.selection = Selection::None;
            self.load_fields();
            return true;
        }
        false
    }

    pub fn node_at(&self, node: &str) -> Option<(f32, f32)> {
        self.node_pos.get(&self.pos_key(node)).copied()
    }

    pub fn board_view_key(&self) -> String {
        format!(
            "{}:{}:{}",
            self.scenario.as_deref().unwrap_or(""),
            self.section.index(),
            self.focus
        )
    }

    /// Fit the cards into the canvas the first time this view is shown.
    pub fn consider_fit(&mut self, view: [f32; 4], bounds: [f32; 4]) -> bool {
        self.graph_view = view;
        self.graph_bounds = bounds;
        let key = self.board_view_key();
        if self.graph_fit_for == key || view[2] < 40.0 || view[3] < 40.0 {
            return false;
        }
        self.apply_fit(view, bounds);
        self.graph_fit_for = key;
        true
    }

    pub fn fit_board(&mut self) {
        self.graph_fit_for.clear();
        if self.graph_view[2] > 40.0 {
            self.apply_fit(self.graph_view, self.graph_bounds);
            self.graph_fit_for = self.board_view_key();
        }
    }

    fn apply_fit(&mut self, view: [f32; 4], bounds: [f32; 4]) {
        let bw = (bounds[2] - bounds[0]).max(1.0);
        let bh = (bounds[3] - bounds[1]).max(1.0);
        let zoom = ((view[2] - 48.0) / bw)
            .min((view[3] - 48.0) / bh)
            .clamp(0.22, 1.2);
        self.graph_zoom = zoom;
        self.graph_pan = (
            (view[2] - bw * zoom) / 2.0 - bounds[0] * zoom,
            (view[3] - bh * zoom) / 2.0 - bounds[1] * zoom,
        );
    }

    /// Zoom about a point in the canvas. Positive factor grows the cards.
    pub fn zoom_board_at(&mut self, factor: f32, at: (f32, f32)) {
        let old = self.graph_zoom.max(0.05);
        let new = (old * factor).clamp(0.22, 2.6);
        self.graph_pan.0 = at.0 - (at.0 - self.graph_pan.0) * (new / old);
        self.graph_pan.1 = at.1 - (at.1 - self.graph_pan.1) * (new / old);
        self.graph_zoom = new;
        self.graph_fit_for = self.board_view_key();
    }

    pub fn zoom_board(&mut self, delta: f32) {
        let factor = if delta >= 0.0 { 1.2 } else { 1.0 / 1.2 };
        let at = (self.graph_view[2] * 0.5, self.graph_view[3] * 0.5);
        self.zoom_board_at(factor, at);
    }

    /// ⌘= / ⌘−: grow or shrink the whole interface (page zoom), not the board camera.
    pub fn nudge_ui_zoom(&mut self, direction: i8) {
        self.ui_zoom_user = crate::shell::nudge_user_zoom(self.ui_zoom_user, direction);
    }

    /// ⌘0: back to the display-fit size.
    pub fn reset_ui_zoom(&mut self) {
        self.ui_zoom_user = 1.0;
    }

    pub fn wheel_board(&mut self, dx: f32, dy: f32, precise: bool, at: (f32, f32)) {
        if precise {
            self.graph_pan.0 += dx;
            self.graph_pan.1 += dy;
            self.graph_fit_for = self.board_view_key();
            return;
        }
        if dy == 0.0 {
            return;
        }
        let factor = 1.08_f32.powf(-dy / 40.0);
        // Zoom toward the selected card when it is on this view; else the cursor.
        let focal = self
            .selection_world_point()
            .map(|(x, y)| {
                let z = self.graph_zoom.max(0.05);
                (x * z + self.graph_pan.0, y * z + self.graph_pan.1)
            })
            .unwrap_or(at);
        self.zoom_board_at(factor, focal);
    }

    fn selection_world_point(&self) -> Option<(f32, f32)> {
        let id = match &self.selection {
            Selection::Place(id) if self.focus.is_empty() => format!("place:{id}"),
            Selection::Place(id) => format!("keep:{id}"),
            Selection::Person(id) => format!("person:{id}"),
            Selection::Item(id) => format!("item:{id}"),
            _ => return None,
        };
        self.node_at(&id)
    }

    pub fn grabbing_card(&self) -> bool {
        self.node_grab.is_some()
    }

    pub fn drag_board(&mut self, d: &Drag) {
        match d.phase {
            Phase::Down => self.pan_grab = Some(self.graph_pan),
            Phase::Move => {
                if let Some((x, y)) = self.pan_grab {
                    self.graph_pan = (x + d.dx, y + d.dy);
                    self.graph_fit_for = self.board_view_key();
                }
            }
            Phase::Up => {
                if d.cancelled() {
                    if let Some(at) = self.pan_grab {
                        self.graph_pan = at;
                    }
                }
                self.pan_grab = None;
            }
        }
    }

    /// Move a card. `shown` is where it was drawn if it has never been dragged.
    /// Positions stay in this window; Save does not write them.
    pub fn drag_node(&mut self, node: &str, shown: (f32, f32), d: &Drag) {
        let key = self.pos_key(node);
        match d.phase {
            Phase::Down => {
                let at = self.node_pos.get(&key).copied().unwrap_or(shown);
                self.node_grab = Some((key, at.0, at.1));
                self.pan_grab = None;
            }
            Phase::Move => {
                if d.dx.hypot(d.dy) < 4.0 {
                    return;
                }
                let Some((key, x, y)) = self.node_grab.clone() else {
                    return;
                };
                if key != self.pos_key(node) {
                    return;
                }
                let z = self.graph_zoom.max(0.05);
                self.node_pos.insert(key, (x + d.dx / z, y + d.dy / z));
            }
            Phase::Up => {
                if d.cancelled() {
                    if let Some((key, x, y)) = self.node_grab.clone() {
                        self.node_pos.insert(key, (x, y));
                    }
                }
                self.node_grab = None;
            }
        }
    }

    pub fn select_node(&mut self, node: &str) {
        let Some((kind, rest)) = node.split_once(':') else {
            return;
        };
        match kind {
            "place" => self.select_place(rest),
            "keep" => self.select_place_here(rest),
            "feat" => {
                if let Some((place, id)) = rest.split_once(':') {
                    self.select_feature(place, id);
                }
            }
            "person" => self.select_person(rest),
            "item" => self.select_item(rest),
            "threat" => self.select_threat(rest),
            "fact" => self.select_fact(rest),
            "aim" => {
                if let Ok(index) = rest.parse() {
                    self.select_aim(index);
                }
            }
            "sheet" => self.select_sheet(rest),
            _ => {}
        }
    }

    /// A spot in the middle of what the canvas is showing, in world points.
    pub fn drop_point(&self) -> (f32, f32) {
        let z = self.graph_zoom.max(0.05);
        let w = if self.graph_view[2] > 1.0 {
            self.graph_view[2]
        } else {
            720.0
        };
        let h = if self.graph_view[3] > 1.0 {
            self.graph_view[3]
        } else {
            520.0
        };
        (
            (w * 0.5 - self.graph_pan.0) / z,
            (h * 0.5 - self.graph_pan.1) / z,
        )
    }

    pub(crate) fn pos_key(&self, node: &str) -> String {
        format!("{}|{node}", self.scenario.as_deref().unwrap_or(""))
    }

    pub fn board_begin_connect(&mut self, from: &str, tip: (f32, f32)) {
        self.board_connect = Some(BoardConnect {
            from: from.to_string(),
            tip,
        });
        self.board_reverse = None;
        self.graph_edge = None;
        self.status = format!("Connect from {from} — drop on another place, or Esc.");
    }

    pub fn board_connect_tip(&mut self, tip: (f32, f32)) {
        if let Some(connect) = &mut self.board_connect {
            connect.tip = tip;
        }
    }

    pub fn board_cancel_connect(&mut self) {
        self.board_connect = None;
        if self.status.starts_with("Connect from ") {
            self.status.clear();
        }
    }

    pub fn board_try_complete_connect(&mut self, to: &str) -> bool {
        let Some(connect) = self.board_connect.take() else {
            return false;
        };
        if connect.from == to {
            self.board_connect = Some(connect);
            return true;
        }
        let from = connect.from;
        self.connect(&from, to);
        let has_return = self
            .open_scenario()
            .and_then(|scene| scene.places.iter().find(|place| place.id == to))
            .is_some_and(|place| place.exits.iter().any(|exit| exit == &from));
        if has_return {
            self.board_reverse = None;
            self.status = format!("Linked {from} → {to}.");
        } else {
            self.board_reverse = Some((to.to_string(), from.clone()));
            self.status = format!("Linked {from} → {to}. Link back?");
        }
        self.graph_edge = Some((from, to.to_string()));
        true
    }

    pub fn board_accept_reverse(&mut self) {
        if let Some((from, to)) = self.board_reverse.take() {
            self.connect(&from, &to);
            self.status = format!("Linked {from} → {to}.");
        }
    }

    pub fn board_hit_place(
        &self,
        world: (f32, f32),
        cards: &[(String, f32, f32, f32, f32)],
    ) -> Option<String> {
        cards
            .iter()
            .rev()
            .find(|(_, x, y, w, h)| {
                world.0 >= *x && world.0 <= *x + *w && world.1 >= *y && world.1 <= *y + *h
            })
            .map(|(id, _, _, _, _)| id.clone())
    }

    pub fn select_graph_edge(&mut self, from: &str, to: &str) {
        self.graph_edge = Some((from.to_string(), to.to_string()));
        self.board_connect = None;
        self.open_place_doors(from);
    }

    pub fn open_place_doors(&mut self, id: &str) {
        self.selection = Selection::Place(id.to_string());
        self.section = Section::Locations;
        self.set_draft("@inspector.tab", "Doors");
        self.load_fields();
    }

    pub fn toggle_graph_edge_lock(&mut self) {
        let Some((from, to)) = self.graph_edge.clone() else {
            return;
        };
        let locked = {
            let Some(scene) = self.open_scenario() else {
                return;
            };
            scene
                .places
                .iter()
                .find(|place| place.id == from)
                .and_then(|place| place.doors.iter().find(|door| door.to == to))
                .is_some_and(|door| door.locked)
        };
        if let Some(scene) = self.open_scenario_mut() {
            if let Some(place) = scene.places.iter_mut().find(|p| p.id == from) {
                if let Some(door) = place.doors.iter_mut().find(|door| door.to == to) {
                    door.locked = !locked;
                    if !door.locked {
                        door.opens_with.clear();
                        door.force = false;
                    }
                } else if !locked {
                    place.doors.push(Door {
                        to: to.clone(),
                        locked: true,
                        ..Door::default()
                    });
                }
            }
        }
        self.dirty = true;
        self.load_fields();
    }

    pub fn disconnect_graph_edge(&mut self) {
        if let Some((from, to)) = self.graph_edge.clone() {
            self.disconnect(&from, &to);
        }
    }

    pub fn start_place_draft(&mut self, at: Option<(f32, f32)>) {
        if self.refuse_locked_scenario() {
            return;
        }
        let (x, y) = at.unwrap_or_else(|| self.drop_point());
        self.board_draft = Some(BoardDraft {
            x,
            y,
            name: TextEdit::new("New place"),
        });
        self.board_connect = None;
        self.graph_edge = None;
        self.section = Section::Locations;
        self.focus_stack.clear();
        self.focus.clear();
    }

    pub fn board_draft_mut(&mut self) -> Option<&mut TextEdit> {
        self.board_draft.as_mut().map(|draft| &mut draft.name)
    }

    pub fn commit_place_draft(&mut self) {
        if self.refuse_locked_scenario() {
            self.board_draft = None;
            return;
        }
        let Some(draft) = self.board_draft.take() else {
            return;
        };
        let name = draft.name.text.trim().to_string();
        let name = if name.is_empty() {
            "New place".into()
        } else {
            name
        };
        let id = {
            let Some(scene) = self.open_scenario_mut() else {
                return;
            };
            let id = fresh_id(
                &scene
                    .places
                    .iter()
                    .map(|p| p.id.clone())
                    .collect::<Vec<_>>(),
                "place",
            );
            scene.places.push(Place {
                id: id.clone(),
                name,
                ..Default::default()
            });
            id
        };
        self.node_pos
            .insert(self.pos_key(&format!("place:{id}")), (draft.x, draft.y));
        self.dirty = true;
        self.select_place(&id);
    }

    pub fn stamp_place_at_center(&mut self) {
        self.start_place_draft(None);
    }

    /// World point under a board pointer press (local to `graph-view`).
    pub fn board_world_from_view(&self, local: (f32, f32)) -> (f32, f32) {
        let z = self.graph_zoom.max(0.05);
        (
            (local.0 - self.graph_pan.0) / z,
            (local.1 - self.graph_pan.1) / z,
        )
    }

    pub fn mark_place_as_start(&mut self, id: &str) {
        if self.refuse_locked_scenario() {
            return;
        }
        let Some(scene) = self.open_scenario_mut() else {
            return;
        };
        if !scene.places.iter().any(|place| place.id == id) {
            return;
        }
        scene.starting = id.to_string();
        self.dirty = true;
        self.load_fields();
        self.status = format!("Starting place is {id}.");
    }

    pub fn mark_place_as_end(&mut self, id: &str) {
        if self.refuse_locked_scenario() {
            return;
        }
        let Some(scene) = self.open_scenario_mut() else {
            return;
        };
        if !scene.places.iter().any(|place| place.id == id) {
            return;
        }
        scene.ending = id.to_string();
        self.dirty = true;
        self.load_fields();
        self.status = format!("Ending place is {id}.");
    }

    pub fn board_remove_place(&mut self, id: &str) {
        self.select_place(id);
        self.edit_entity_order(None);
    }

    pub fn add_feature_here(&mut self) {
        let place_id = if !self.focus.is_empty() {
            self.focus.clone()
        } else if let Selection::Place(id) = &self.selection {
            id.clone()
        } else {
            return;
        };
        let feature_id = {
            let Some(scene) = self.open_scenario_mut() else {
                return;
            };
            let Some(place) = scene.places.iter_mut().find(|place| place.id == place_id) else {
                return;
            };
            let feature_id = fresh_id(
                &place
                    .features
                    .iter()
                    .map(|f| f.id.clone())
                    .collect::<Vec<_>>(),
                "feature",
            );
            place.features.push(Feature {
                id: feature_id.clone(),
                name: "New feature".into(),
                ..Default::default()
            });
            feature_id
        };
        self.dirty = true;
        self.select_feature(&place_id, &feature_id);
    }

    pub fn assign_selection_to_place(&mut self, place_id: &str) {
        match self.selection.clone() {
            Selection::Person(id) => {
                if let Some(scene) = self.open_scenario_mut() {
                    if let Some(person) = scene.people.iter_mut().find(|row| row.id == id) {
                        person.place = place_id.to_string();
                        self.dirty = true;
                    }
                }
            }
            Selection::Item(id) => {
                if let Some(scene) = self.open_scenario_mut() {
                    if let Some(item) = scene.items.iter_mut().find(|row| row.id == id) {
                        item.at = place_id.to_string();
                        self.dirty = true;
                    }
                }
            }
            Selection::Threat(id) => {
                if let Some(scene) = self.open_scenario_mut() {
                    if let Some(threat) = scene.threats.iter_mut().find(|row| row.id == id) {
                        threat.place = place_id.to_string();
                        self.dirty = true;
                    }
                }
            }
            _ => {}
        }
        self.load_fields();
    }

    pub fn place_selection_on_focus(&mut self) {
        if self.focus.is_empty() {
            return;
        }
        let place = self.focus.clone();
        self.assign_selection_to_place(&place);
        self.status = format!("Moved onto {place}.");
    }

    pub fn tidy_board(&mut self) {
        if self.section != Section::Locations || !self.focus.is_empty() {
            // Refit current view; map tidy only on the overview.
            self.fit_board();
            return;
        }
        let places: Vec<String> = self
            .open_scenario()
            .map(|scene| scene.places.iter().map(|place| place.id.clone()).collect())
            .unwrap_or_default();
        if places.is_empty() {
            return;
        }
        let cols = (places.len() as f32).sqrt().ceil().max(1.0) as usize;
        const COL_W: f32 = 248.0;
        const GAP_X: f32 = 48.0;
        const GAP_Y: f32 = 36.0;
        const PAD: f32 = 20.0;
        const CARD_H: f32 = 92.0;
        let scenario = self.scenario.clone().unwrap_or_default();
        for (index, id) in places.into_iter().enumerate() {
            let x = PAD + (index % cols) as f32 * (COL_W + GAP_X);
            let y = PAD + (index / cols) as f32 * (CARD_H + GAP_Y);
            let key = format!("{scenario}|place:{id}");
            self.node_pos.insert(key, (x, y));
        }
        self.fit_board();
    }

    pub fn pan_selection_into_view(&mut self) {
        let id = match &self.selection {
            Selection::Place(id) => format!("place:{id}"),
            Selection::Person(id) => format!("person:{id}"),
            Selection::Item(id) => format!("item:{id}"),
            _ => return,
        };
        let Some((x, y)) = self.node_at(&id) else {
            return;
        };
        let z = self.graph_zoom.max(0.05);
        let view_w = self.graph_view[2].max(1.0);
        let view_h = self.graph_view[3].max(1.0);
        let screen_x = x * z + self.graph_pan.0;
        let screen_y = y * z + self.graph_pan.1;
        let pad = 24.0;
        let card_w = 248.0 * z;
        let card_h = 92.0 * z;
        let mut pan = self.graph_pan;
        if screen_x < pad {
            pan.0 += pad - screen_x;
        } else if screen_x + card_w > view_w - pad {
            pan.0 -= screen_x + card_w - (view_w - pad);
        }
        if screen_y < pad {
            pan.1 += pad - screen_y;
        } else if screen_y + card_h > view_h - pad {
            pan.1 -= screen_y + card_h - (view_h - pad);
        }
        if pan != self.graph_pan {
            self.graph_pan = pan;
            self.graph_fit_for = self.board_view_key();
        }
    }

    pub fn save_board_view(&mut self) {
        let Some(id) = self.scenario.clone() else {
            return;
        };
        self.board_views.insert(
            id,
            BoardView {
                pan: self.graph_pan,
                zoom: self.graph_zoom,
                focus: self.focus.clone(),
                section: self.section.index(),
            },
        );
        self.status = "Board view saved.".into();
    }

    pub fn restore_board_view(&mut self) {
        let Some(id) = self.scenario.clone() else {
            return;
        };
        let Some(view) = self.board_views.get(&id).cloned() else {
            self.status = "No saved board view.".into();
            return;
        };
        self.graph_pan = view.pan;
        self.graph_zoom = view.zoom;
        self.set_section(view.section);
        if view.focus.is_empty() {
            self.show_map();
        } else {
            self.enter_place(&view.focus);
        }
        self.graph_fit_for = self.board_view_key();
        self.status = "Board view restored.".into();
    }

    pub fn toggle_board_filter_locked(&mut self) {
        self.board_filter_locked = !self.board_filter_locked;
        // Remapped cards change the layout; drop an in-flight wire and refit.
        self.board_cancel_connect();
        self.graph_fit_for.clear();
        if self.board_filter_locked {
            let any_lock = self.open_scenario().is_some_and(|scene| {
                scene
                    .places
                    .iter()
                    .any(|place| place.doors.iter().any(|door| door.locked))
            });
            self.status = if any_lock {
                "Showing places with locked exits.".into()
            } else {
                "Locked exits only — none on this board.".into()
            };
        } else if self.status.starts_with("Locked exits only")
            || self.status.starts_with("Showing places with locked")
        {
            self.status.clear();
        }
    }

    pub fn graph_edge_locked(&self) -> bool {
        let Some((from, to)) = &self.graph_edge else {
            return false;
        };
        self.open_scenario()
            .and_then(|scene| scene.places.iter().find(|place| place.id == *from))
            .and_then(|place| place.doors.iter().find(|door| door.to == *to))
            .is_some_and(|door| door.locked)
    }

    pub fn select_feature(&mut self, place: &str, id: &str) {
        self.selection = Selection::Feature {
            place: place.to_string(),
            id: id.to_string(),
        };
        self.load_fields();
    }

    pub fn select_person(&mut self, id: &str) {
        self.selection = Selection::Person(id.to_string());
        self.load_fields();
    }

    pub fn select_item(&mut self, id: &str) {
        self.selection = Selection::Item(id.to_string());
        self.load_fields();
    }

    pub fn select_fact(&mut self, id: &str) {
        self.selection = Selection::Fact(id.to_string());
        self.load_fields();
    }

    pub fn select_aim(&mut self, index: usize) {
        self.selection = Selection::Aim(index);
        self.load_fields();
    }

    pub fn select_threat(&mut self, id: &str) {
        self.selection = Selection::Threat(id.to_string());
        self.load_fields();
    }

    pub fn select_sheet(&mut self, id: &str) {
        self.selection = Selection::Sheet(id.to_string());
        self.section = Section::Sheets;
        self.load_fields();
    }

    pub fn show_rules(&mut self) {
        if !self.keep_rules_draft() {
            return;
        }
        self.community_open = true;
        self.shop_open = true;
        self.enter_surface(Surface::Rules);
        self.rules_mine = false;
        self.book = None;
        self.design_pick = None;
        self.shop_pick = None;
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = false;
        self.selection = Selection::None;
        self.load_fields();
    }

    /// Shop Rule Sets: select a listing for the side panel (does not open the editor).
    pub fn pick_shop_ruleset(&mut self, id: &str) {
        self.platform.store.pick = None;
        self.rules_mine = false;
        self.book = None;
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = false;
        self.selection = Selection::None;
        self.pick_shop(&format!("ruleset:{id}"));
    }

    pub fn shop_cart_has(&self, id: &str) -> bool {
        self.shop_cart.iter().any(|row| row == id)
    }

    pub fn toggle_shop_cart(&mut self, id: &str, title: &str) {
        if let Some(index) = self.shop_cart.iter().position(|row| row == id) {
            self.shop_cart.remove(index);
            self.status = format!("{title} removed from cart.");
        } else {
            self.shop_cart.push(id.to_string());
            self.status = format!("{title} added to cart.");
        }
    }

    /// Acquire a shop ruleset into Your Stuff. Built-ins are already owned.
    pub fn buy_shop_ruleset(&mut self, id: &str) {
        if self.books.iter().any(|book| book.id == id) {
            self.status = "Already in your library.".into();
            return;
        }
        if id == "card-struggle" {
            self.add_from_shelf("card-struggle");
            self.shop_cart
                .retain(|row| row != id && row != "ruleset:card-struggle");
            return;
        }
        self.status = "That ruleset is not for sale yet.".into();
    }

    /// Acquire a shop scenario into Your Stuff.
    pub fn buy_shop_scenario(&mut self, id: &str) {
        if self
            .scenarios
            .iter()
            .any(|scene| scene.id == id && !scene.file.is_empty())
        {
            self.status = "Already in your library.".into();
            return;
        }
        if id == "vestry-lamp" {
            self.add_from_shelf("vestry-lamp");
            self.shop_cart
                .retain(|row| row != id && row != "scenario:vestry-lamp" && row != "vestry-lamp");
            return;
        }
        self.status = "That scenario is not for sale yet.".into();
    }

    /// Acquire a shop asset or pack into Your Stuff. Local files are already owned.
    pub fn buy_shop_asset(&mut self, id: &str) {
        let _ = id;
        self.status = "Already in your library.".into();
    }

    pub fn show_screens(&mut self) {
        self.enter_surface(Surface::Rules);
        self.rest_rules_nav();
        self.screens = true;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.designer.hover = None;
        self.designer.dragging = None;
        self.selection = Selection::None;
        self.load_fields();
    }

    /// Open a bound entry's real editor: Engine values, or a Table settings tab.
    pub fn open_bound_editor(&mut self, destination: &str) {
        match destination {
            "Dice" | "Mechanics" | "Cover" | "Tabs" | "Waiting" | "Characters" => {
                self.show_screens();
                self.drafts
                    .entry("@screens.settings_tab".into())
                    .or_insert_with(|| TextEdit::new(""))
                    .text = destination.to_string();
            }
            _ => self.show_engine(),
        }
    }

    pub fn show_engine(&mut self) {
        self.enter_surface(Surface::Rules);
        self.rest_rules_nav();
        self.screens = false;
        self.engine = true;
        self.world = false;
        self.kit = false;
        self.selection = Selection::None;
        self.load_fields();
        let Some(book) = self.open_book_doc() else {
            return;
        };
        if book.built_in || book.runtime_status == "invalid" || self.engine_draft().is_some() {
            return;
        }
        let Some(spec) = book
            .kernels
            .as_ref()
            .and_then(|wire| serde_json::from_value::<EngineSpec>(wire.clone()).ok())
            .filter(|spec| spec.supported(&self.kernel_catalog))
        else {
            return;
        };
        self.engine_drafts
            .insert(book.id.clone(), EngineDraft::new(spec, true));
    }

    pub fn show_world(&mut self) {
        self.enter_surface(Surface::Rules);
        self.rest_rules_nav();
        self.screens = false;
        self.engine = false;
        self.world = true;
        self.kit = false;
        self.selection = Selection::None;
        let world_drafts: Vec<(String, String)> = self
            .drafts
            .iter()
            .filter(|(key, _)| key.starts_with("@world."))
            .map(|(key, edit)| (key.clone(), edit.text.clone()))
            .collect();
        self.load_fields();
        for (key, value) in world_drafts {
            self.drafts.insert(key, TextEdit::new(value));
        }
        self.world_enter();
    }

    /// World catalog for the open ruleset, or the scenario's bound ruleset.
    pub fn bound_world(&self) -> serde_json::Value {
        if let Some(book) = self.open_book_doc() {
            if book.world.is_object() {
                return book.world.clone();
            }
        }
        let ruleset = self
            .open_scenario()
            .map(|scene| scene.ruleset.as_str())
            .unwrap_or("");
        self.books
            .iter()
            .find(|book| book.id == ruleset)
            .map(|book| book.world.clone())
            .unwrap_or_else(|| serde_json::json!({}))
    }

    pub fn world_climate_choices(&self) -> Vec<(String, String)> {
        let mut rows = vec![("".into(), "None".into())];
        let world = self.bound_world();
        let climates = world.get("climates").and_then(|v| v.as_object());
        if let Some(map) = climates {
            for (id, row) in map {
                let label = row
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id.as_str());
                rows.push((id.clone(), label.to_string()));
            }
        } else {
            for (id, label) in [
                ("lit", "Lit"),
                ("dim", "Dim"),
                ("fog", "Fog"),
                ("darkness", "Darkness"),
                ("pitch", "Pitch black"),
            ] {
                rows.push((id.into(), label.into()));
            }
        }
        rows
    }

    pub fn world_surface_choices(&self) -> Vec<(String, String)> {
        let mut rows = vec![("".into(), "None".into())];
        let world = self.bound_world();
        let surfaces = world
            .get("surfaces")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_else(|| {
                ["wood", "stone", "gravel", "leaves", "mud"]
                    .into_iter()
                    .map(|s| serde_json::Value::String(s.into()))
                    .collect()
            });
        for value in surfaces {
            if let Some(id) = value.as_str() {
                let label = {
                    let mut chars = id.chars();
                    match chars.next() {
                        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
                        None => id.to_string(),
                    }
                };
                rows.push((id.to_string(), label));
            }
        }
        rows
    }

    pub fn world_clock_ops(&self) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        let world = self.bound_world();
        if let Some(map) = world.get("clock_ops").and_then(|v| v.as_object()) {
            for (id, row) in map {
                let label = row
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id.as_str());
                rows.push((id.clone(), label.to_string()));
            }
        }
        if rows.is_empty() {
            for (id, label) in [
                ("note", "Note"),
                ("cast_off", "Cast off"),
                ("close_in", "Close in"),
                ("draw", "Draw"),
                ("climate", "Set climate"),
                ("break_item", "Break item"),
                ("unlock_ability", "Unlock ability"),
                ("status", "Apply status"),
                ("emit_event", "Emit event"),
                ("effect", "Run effects"),
            ] {
                rows.push((id.into(), label.into()));
            }
        }
        rows
    }

    pub fn world_trigger_kinds(&self) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        let world = self.bound_world();
        if let Some(map) = world.get("trigger_kinds").and_then(|v| v.as_object()) {
            for (id, row) in map {
                let label = row
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id.as_str());
                rows.push((id.clone(), label.to_string()));
            }
        }
        if rows.is_empty() {
            for (id, label) in [
                ("place_round", "Place round"),
                ("combat_round", "Combat round"),
                ("item_use", "Item used"),
                ("move", "Moved"),
                ("status_tick", "Status tick"),
                ("stat_below", "Stat below"),
                ("event", "Named event"),
                ("manual", "Manual"),
            ] {
                rows.push((id.into(), label.into()));
            }
        }
        rows
    }

    pub fn world_clock_op_params(&self, op: &str) -> Vec<String> {
        let world = self.bound_world();
        world
            .get("clock_ops")
            .and_then(|v| v.get(op))
            .and_then(|v| v.get("params"))
            .and_then(|v| v.as_array())
            .map(|rows| {
                rows.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn world_trigger_params(&self, kind: &str) -> Vec<String> {
        let world = self.bound_world();
        world
            .get("trigger_kinds")
            .and_then(|v| v.get(kind))
            .and_then(|v| v.get("params"))
            .and_then(|v| v.as_array())
            .map(|rows| {
                rows.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn world_clock_types_for(&self, attach: &str) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        let world = self.bound_world();
        if let Some(map) = world.get("clock_types").and_then(|v| v.as_object()) {
            for (id, row) in map {
                let ok = row
                    .get("attach")
                    .and_then(|v| v.as_array())
                    .map(|list| {
                        list.iter()
                            .any(|v| v.as_str() == Some(attach) || v.as_str() == Some("world"))
                    })
                    .unwrap_or(true);
                if !ok {
                    continue;
                }
                let label = row
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id.as_str());
                rows.push((id.clone(), label.to_string()));
            }
        }
        if rows.is_empty() {
            rows.push((attach.into(), attach.to_string()));
        }
        rows
    }

    pub fn encounter_choices(&self) -> Vec<(String, String)> {
        let mut rows = vec![("".into(), "None".into())];
        if let Some(scene) = self.open_scenario() {
            for threat in &scene.threats {
                let label = if threat.name.trim().is_empty() {
                    threat.id.clone()
                } else {
                    format!("{} · {}", threat.name, threat.id)
                };
                rows.push((threat.id.clone(), label));
            }
        }
        rows
    }

    /// The open scenario's items by id. An authored id with no item stays listed
    /// as missing so the author can see it and pick a real one.
    pub fn item_id_choices(&self, current: &str) -> Vec<(String, String)> {
        let mut rows = vec![("".into(), "None".into())];
        if let Some(scene) = self.open_scenario() {
            for item in &scene.items {
                let label = if item.name.trim().is_empty() {
                    item.id.clone()
                } else {
                    format!("{} · {}", item.name, item.id)
                };
                rows.push((item.id.clone(), label));
            }
        }
        let current = current.trim();
        if !current.is_empty() && !rows.iter().any(|(id, _)| id == current) {
            rows.push((current.to_string(), format!("{current} (missing item)")));
        }
        rows
    }

    pub fn place_id_choices(&self) -> Vec<(String, String)> {
        let mut rows = vec![("".into(), "Any".into())];
        if let Some(scene) = self.open_scenario() {
            for place in &scene.places {
                let label = if place.name.trim().is_empty() {
                    place.id.clone()
                } else {
                    format!("{} · {}", place.name, place.id)
                };
                rows.push((place.id.clone(), label));
            }
        }
        rows
    }

    /// Conditions the bound ruleset's world defines (the defaults when it has none).
    pub fn status_choices(&self) -> Vec<(String, String)> {
        let mut rows: Vec<(String, String)> = vec![("".into(), "None".into())];
        let listed: Vec<String> = self
            .bound_world()
            .get("statuses")
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .filter(|items: &Vec<String>| !items.is_empty())
            .unwrap_or_else(|| {
                crate::world_edit::default_world()["statuses"]
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default()
            });
        rows.extend(listed.into_iter().map(|name| (name.clone(), name)));
        rows
    }

    pub fn chance_choices() -> Vec<(String, String)> {
        vec![
            ("".into(), "Always".into()),
            ("0.25".into(), "25%".into()),
            ("0.5".into(), "50% · coin flip".into()),
            ("0.75".into(), "75%".into()),
            ("0.1".into(), "10% · rare".into()),
        ]
    }

    pub fn shape_choices() -> Vec<(String, String)> {
        vec![
            ("schedule".into(), "Schedule (after N ticks)".into()),
            ("progress".into(), "Progress (fill meter)".into()),
        ]
    }

    pub fn visibility_choices() -> Vec<(String, String)> {
        vec![
            ("gm".into(), "GM only".into()),
            ("player".into(), "Player".into()),
            ("hidden".into(), "Hidden".into()),
        ]
    }

    pub fn stat_choices() -> Vec<(String, String)> {
        vec![
            ("hp".into(), "HP".into()),
            ("max_hp".into(), "Max HP".into()),
            ("sanity".into(), "Sanity".into()),
            ("stress".into(), "Stress".into()),
        ]
    }

    pub fn who_choices() -> Vec<(String, String)> {
        vec![
            ("self".into(), "Self".into()),
            ("owner".into(), "Owner".into()),
            ("actor".into(), "Actor".into()),
            ("target".into(), "Target".into()),
        ]
    }

    pub fn role_choices() -> Vec<(String, String)> {
        vec![
            ("".into(), "Any".into()),
            ("taken".into(), "Hits taken".into()),
            ("dealt".into(), "Hits dealt".into()),
        ]
    }

    pub fn compare_choices() -> Vec<(String, String)> {
        vec![
            ("gte".into(), "At least (≥)".into()),
            ("gt".into(), "More than (>)".into()),
            ("eq".into(), "Exactly (=)".into()),
        ]
    }

    fn engine_template_named(&self, name: &str) -> Option<EngineSpec> {
        serde_json::from_value::<EngineSpec>(self.kernel_catalog.templates.get(name)?.clone())
            .ok()
            .filter(|spec| spec.supported(&self.kernel_catalog))
    }

    pub fn can_start_engine(&self) -> bool {
        self.can_start_engine_named(KernelSpec::HOST)
    }

    /// A custom book with no declarative kernel gets its plan from its rules.
    ///
    /// Starter buttons are not how that book begins to roll. A kernel draft
    /// already stored on the book (`kernels` / `declarative`) is unchanged.
    pub fn compiles_from_rules(&self) -> bool {
        self.open_book_doc().is_some_and(|book| {
            !book.built_in
                && book.kernels.is_none()
                && book.runtime_status != "declarative"
                && book.runtime_status != "authored"
                && book.runtime_status != "builtin"
                && book.runtime_status != "invalid"
        })
    }

    pub fn can_start_engine_named(&self, name: &str) -> bool {
        self.open_book_doc().is_some_and(|book| {
            !book.built_in
                && book.kernels.is_none()
                && book.runtime_status != "invalid"
                && book.runtime_status != "authored"
                && book.runtime_status != "builtin"
                && self.families.iter().any(|family| family.id == book.family)
        }) && self.engine_template_named(name).is_some()
    }

    /// Blank / written custom books can attach the authored success-pool runtime.
    pub fn can_enable_authored_pool(&self) -> bool {
        self.open_book_doc().is_some_and(|book| {
            !book.built_in
                && book.kernels.is_none()
                && book.runtime_status != "invalid"
                && book.runtime_status != "builtin"
                && book.family != "pool"
                && self.families.iter().any(|family| family.id == "pool")
        })
    }

    pub fn enable_authored_pool(&mut self) {
        if !self.can_enable_authored_pool() {
            return;
        }
        let Some(id) = self.book.clone() else { return };
        let Some(book) = self.books.iter_mut().find(|book| book.id == id) else {
            return;
        };
        book.family = "pool".into();
        self.engine_drafts.remove(&id);
        self.dirty = true;
        self.status = "Dice pool attached. Save to make Act roll Attribute+Skill.".into();
        self.save();
    }

    pub fn start_engine(&mut self) {
        self.start_engine_named(KernelSpec::HOST);
    }

    pub fn start_engine_named(&mut self, name: &str) {
        if self.engine_draft().is_none() && self.can_start_engine_named(name) {
            if let (Some(id), Some(spec)) = (self.book.clone(), self.engine_template_named(name)) {
                self.engine_drafts.insert(id, EngineDraft::new(spec, false));
            }
        }
        if self.engine_draft().is_some() {
            self.draft_mut("@engine.pane").text = "starter".into();
        }
    }

    pub fn engine_draft(&self) -> Option<&EngineDraft> {
        self.engine_drafts.get(self.book.as_ref()?)
    }

    pub fn engine_edit(&mut self) -> &mut EngineDraft {
        self.engine_drafts
            .get_mut(self.book.as_ref().expect("open Engine book"))
            .expect("Engine draft control without a draft")
    }

    pub fn discard_engine(&mut self) {
        let Some(id) = self.book.clone() else { return };
        if let Some(draft) = self.engine_drafts.remove(&id) {
            if let Some(spec) = draft.saved {
                self.engine_drafts.insert(id, EngineDraft::new(spec, true));
            }
        }
    }

    pub fn preview_engine(&mut self) {
        let Some(draft) = self.engine_draft() else {
            return;
        };
        if let Some(quorum) = &draft.quorum {
            let result = quorum.spec().and_then(|spec| {
                crate::catalog::preview_quorum(&spec, &draft.action, &quorum.sample_role)
            });
            if result.is_ok() {
                self.inspector.set_open(true);
            }
            let draft = self.engine_edit();
            draft.changed();
            match result {
                Ok(preview) => draft.quorum.as_mut().unwrap().preview = Some(preview),
                Err(error) => draft.note = error,
            }
            return;
        }
        let result = draft.spec().and_then(|spec| {
            let EngineSpec::Pool(spec) = spec else {
                unreachable!("Quorum preview is handled separately");
            };
            let action = spec.actions.iter().find(|action| action.id == draft.action);
            if action.is_none() && !draft.plays().any(|play| play.id == draft.action) {
                return Err("Select an action or card play to preview.".into());
            }
            let face = if action.is_some_and(|action| action.roll.is_some()) {
                engine_number(&draft.face, "Sample die face")?
            } else {
                1
            };
            crate::catalog::preview_kernel(&spec, &draft.action, face)
        });
        if result.is_ok() {
            self.inspector.set_open(true);
        }
        let draft = self.engine_edit();
        draft.changed();
        match result {
            Ok(preview) => draft.preview = Some(preview),
            Err(error) => draft.note = error,
        }
    }

    pub fn save_engine(&mut self) {
        let Some(draft) = self.engine_draft().filter(|draft| draft.dirty()) else {
            return;
        };
        let Some(book) = self.open_book_doc().filter(|book| !book.built_in) else {
            return;
        };
        let first = book.revision.is_empty();
        let result: Result<(Book, EngineSpec), String> = (|| {
            let spec = draft.spec()?;
            if !first
                && book.family != "quorum"
                && matches!(spec, EngineSpec::Quorum(_))
                && (self.dirty || {
                    let edited = self.rules_with_drafts(book)?;
                    edited.mechanics != book.mechanics || edited.wait_lines != book.wait_lines
                })
            {
                return Err(
                    "Save your Book and Screens changes before switching this ruleset to Quorum."
                        .into(),
                );
            }
            let book = if first {
                self.rules_with_drafts(book)?
            } else {
                book.clone()
            };
            let spec = crate::catalog::check_kernel(&spec)?;
            if cfg!(test) {
                return Err("Use an isolated rules profile to test saving.".into());
            }
            let saved = crate::catalog::save_kernel(&book, &spec)?;
            Ok((saved, spec))
        })();
        match result {
            Ok((saved, spec)) => {
                if let Some(book) = self.books.iter_mut().find(|book| book.id == saved.id) {
                    if first || book.family != saved.family {
                        *book = saved;
                        self.dirty = false;
                        self.designer.undo.remove(&book.id);
                        self.seed_rules_rail();
                    } else {
                        // Screens and chapter edits remain local and retain the new revision.
                        book.kernels = saved.kernels;
                        book.revision = saved.revision;
                        book.runtime_status = saved.runtime_status;
                        book.runs = saved.runs;
                    }
                }
                let draft = self.engine_edit();
                draft.saved = Some(spec);
                draft.note = "Engine settings saved.".into();
            }
            Err(error) => self.engine_edit().note = format!("Not written. {error}"),
        }
    }

    fn seed_rules_rail(&mut self) {
        if let Some(name) = self.open_book_doc().map(|book| book.name.clone()) {
            self.drafts
                .entry("book-name".into())
                .and_modify(|edit| edit.text = name.clone())
                .or_insert_with(|| TextEdit::new(&name));
        }
        if let Some(credit) = self.open_book_doc().map(|book| book.credit.clone()) {
            self.seed_credit_drafts("book", &credit);
        }
        self.rules_rail_drafts = self
            .open_book_doc()
            .map(|book| {
                book.screens
                    .rail
                    .iter()
                    .map(|tab| (tab.id.clone(), TextEdit::new(&tab.label)))
                    .collect()
            })
            .unwrap_or_default();
        self.rules_value_drafts = self
            .open_book_doc()
            .map(|book| {
                let mut drafts: HashMap<(bool, String), TextEdit> = book
                    .mechanics
                    .iter()
                    .map(|(key, value)| {
                        let text = value.as_str().map(str::to_owned).unwrap_or_else(|| {
                            serde_json::to_string_pretty(value)
                                .unwrap_or_else(|_| value.to_string())
                        });
                        ((false, key.clone()), TextEdit::new(&text))
                    })
                    .chain(
                        book.wait_lines
                            .iter()
                            .map(|(key, value)| ((true, key.clone()), TextEdit::new(value))),
                    )
                    .collect();
                // Flatten die_kinds.* so Table Designer → Dice can edit colour/type fields.
                if let Some(kinds) = book
                    .mechanics
                    .get("die_kinds")
                    .and_then(|value| value.as_object())
                {
                    for (kind, spec) in kinds {
                        let Some(fields) = spec.as_object() else {
                            continue;
                        };
                        for (field, value) in fields {
                            let text = value
                                .as_str()
                                .map(str::to_owned)
                                .unwrap_or_else(|| value.to_string());
                            drafts.insert(
                                (false, format!("die_kinds.{kind}.{field}")),
                                TextEdit::new(&text),
                            );
                        }
                    }
                }
                drafts
            })
            .unwrap_or_default();
        self.seed_label_drafts();
    }

    /// Choose a die kind's engraving. Saved with the book like any other die look.
    pub fn set_die_kind_pattern(&mut self, kind: &str, pattern: crate::dice::Pattern) {
        self.rules_value_drafts.insert(
            (false, format!("die_kinds.{kind}.pattern")),
            TextEdit::new(pattern.key()),
        );
        self.write_die_kind_field(kind, "pattern");
    }

    pub fn write_die_kind_field(&mut self, kind: &str, field: &str) {
        let key = format!("die_kinds.{kind}.{field}");
        let Some(text) = self
            .rules_value_drafts
            .get(&(false, key))
            .map(|draft| draft.text.trim().to_string())
        else {
            return;
        };
        let next = match field {
            "sides" | "count" | "rim_width" => match text.parse::<i64>() {
                Ok(n) if n > 0 => serde_json::Value::from(n),
                _ => return,
            },
            "keep" => {
                let keep = text.to_lowercase();
                if !matches!(keep.as_str(), "all" | "highest" | "lowest") {
                    return;
                }
                serde_json::Value::from(keep)
            }
            "fill" | "rim" | "ink" => {
                if !(text.starts_with('#') && (text.len() == 7 || text.len() == 9)) {
                    return;
                }
                serde_json::Value::from(text)
            }
            "pattern" => {
                // A pattern is one of the engravings the renderer knows, stored by key.
                let known = crate::dice::Pattern::ALL
                    .iter()
                    .find(|pattern| pattern.key() == text.to_lowercase());
                match known {
                    Some(pattern) => serde_json::Value::from(pattern.key()),
                    None => return,
                }
            }
            "label" => {
                if text.is_empty() || text.chars().count() > 40 {
                    return;
                }
                serde_json::Value::from(text)
            }
            _ => serde_json::Value::from(text),
        };
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let kinds = book
            .mechanics
            .entry("die_kinds".into())
            .or_insert_with(|| serde_json::json!({}));
        let Some(map) = kinds.as_object_mut() else {
            return;
        };
        let row = map
            .entry(kind.to_string())
            .or_insert_with(|| serde_json::json!({}));
        let Some(fields) = row.as_object_mut() else {
            return;
        };
        fields.insert(field.to_string(), next);
        let synced = kinds.clone();
        if let Some(draft) = self
            .rules_value_drafts
            .get_mut(&(false, "die_kinds".into()))
        {
            draft.text = synced.to_string();
        }
        self.dirty = true;
    }

    pub fn edit_rules_value(&mut self, wait: bool, key: &str) -> &mut TextEdit {
        self.rules_value_drafts
            .entry((wait, key.to_string()))
            .or_insert_with(|| TextEdit::new(""))
    }

    fn rules_with_drafts(&self, book: &Book) -> Result<Book, String> {
        let mut book = book.clone();
        for ((wait, key), draft) in &self.rules_value_drafts {
            let text = draft.text.trim();
            if *wait {
                if text.is_empty() || text.chars().count() > 160 {
                    return Err(format!("Wait line {key} must contain 1–160 characters."));
                }
                book.wait_lines.insert(key.clone(), text.to_string());
            } else if let Some(value) = book.mechanics.get_mut(key) {
                if value.is_string() {
                    *value = text.into();
                } else {
                    let next: serde_json::Value = serde_json::from_str(text)
                        .map_err(|_| format!("Enter valid JSON for {key}."))?;
                    if std::mem::discriminant(value) != std::mem::discriminant(&next)
                        || (value.is_i64() && !next.is_i64())
                    {
                        return Err(format!("Keep the same value type for {key}."));
                    }
                    if matches!(
                        key.as_str(),
                        "reactions" | "improvised" | "sanity" | "conditions"
                    ) {
                        if let Some(flag) = next.as_bool() {
                            book.flags.insert(key.clone(), flag);
                        }
                    }
                    if key == "hand_slots" {
                        if let Some(slots) = next.as_i64() {
                            book.flags.insert("hands".into(), slots > 0);
                        }
                    }
                    *value = next;
                }
            }
        }
        Ok(book)
    }

    pub fn edit_rules_rail(&mut self, id: &str) -> &mut TextEdit {
        self.rules_rail_drafts
            .entry(id.to_owned())
            .or_insert_with(|| TextEdit::new(""))
    }

    pub fn write_rules_rail(&mut self, id: &str) {
        let Some(label) = self
            .rules_rail_drafts
            .get(id)
            .map(|draft| draft.text.clone())
        else {
            return;
        };
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if let Some(tab) = book.screens.rail.iter_mut().find(|tab| tab.id == id) {
            tab.label = label;
            self.dirty = true;
        }
    }

    pub fn set_rules_rail_icon(&mut self, id: &str, icon: String) {
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if let Some(tab) = book.screens.rail.iter_mut().find(|tab| tab.id == id) {
            tab.icon = icon;
            self.dirty = true;
        }
    }

    pub fn add_rules_rail_tab(&mut self) {
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let mut n = 1u32;
        let id = loop {
            let candidate = if n == 1 {
                "tab".to_string()
            } else {
                format!("tab-{n}")
            };
            if !book.screens.rail.iter().any(|tab| tab.id == candidate) {
                break candidate;
            }
            n += 1;
            if n > 64 {
                self.status = "Too many custom tabs.".into();
                return;
            }
        };
        let label = "New tab".to_string();
        book.screens.rail.push(RailTab {
            id: id.clone(),
            label: label.clone(),
            icon: String::new(),
        });
        if !book.screens.player.iter().any(|zone| zone.id == id) {
            book.screens.player.push(ScreenZone {
                id: id.clone(),
                title: label,
                blocks: Vec::new(),
            });
        }
        self.dirty = true;
        self.seed_rules_rail();
        self.show_flash("Tab added.");
    }

    pub fn remove_rules_rail_tab(&mut self, id: &str) {
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if book.screens.rail.len() <= 1 {
            self.show_flash("Keep at least one player tab.");
            return;
        }
        if !book.screens.rail.iter().any(|tab| tab.id == id) {
            return;
        }
        book.screens.rail.retain(|tab| tab.id != id);
        let zone_id = if id == "you" { "hero" } else { id };
        // Only drop custom zones; built-in pages stay available for Table Designer.
        if !matches!(id, "play" | "you" | "pack" | "journal" | "hands") {
            book.screens.player.retain(|zone| zone.id != zone_id);
        }
        if self.designer.tab == id || self.designer.tab == zone_id {
            self.designer.tab = book
                .screens
                .rail
                .first()
                .map(|tab| tab.id.clone())
                .unwrap_or_else(|| "play".into());
        }
        self.dirty = true;
        self.seed_rules_rail();
        self.show_flash("Tab removed.");
    }

    pub fn toggle_rules_flag(&mut self, key: &str) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let next = {
            let Some(book) = self
                .books
                .iter_mut()
                .find(|book| Some(&book.id) == self.book.as_ref())
            else {
                return;
            };
            let Some(flag) = book.flags.get_mut(key) else {
                return;
            };
            *flag = !*flag;
            let next = *flag;
            if matches!(key, "reactions" | "improvised" | "sanity" | "conditions") {
                if let Some(value) = book.mechanics.get_mut(key) {
                    *value = serde_json::Value::Bool(next);
                } else {
                    book.mechanics
                        .insert(key.to_string(), serde_json::Value::Bool(next));
                }
            }
            // Hands is rebuilt from hand_slots on reload — keep slots in sync when present.
            if key == "hands" && book.mechanics.contains_key("hand_slots") {
                let slots = if next {
                    book.mechanics
                        .get("hand_slots")
                        .and_then(|value| value.as_i64())
                        .filter(|n| *n > 0)
                        .unwrap_or(2)
                } else {
                    0
                };
                book.mechanics
                    .insert("hand_slots".into(), serde_json::Value::from(slots));
            }
            next
        };
        if matches!(key, "reactions" | "improvised" | "sanity" | "conditions") {
            if let Some(draft) = self.rules_value_drafts.get_mut(&(false, key.to_string())) {
                draft.text = if next { "true".into() } else { "false".into() };
            }
        }
        if key == "hands" {
            if let Some(slots) = self
                .open_book_doc()
                .and_then(|book| book.mechanics.get("hand_slots"))
                .and_then(|value| value.as_i64())
            {
                if let Some(draft) = self
                    .rules_value_drafts
                    .get_mut(&(false, "hand_slots".to_string()))
                {
                    draft.text = slots.to_string();
                }
            }
        }
        self.dirty = true;
    }

    /// Seed default die_kinds chrome when a book has none (Dicebound defaults).
    pub fn seed_die_kinds(&mut self) {
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if book
            .mechanics
            .get("die_kinds")
            .and_then(|value| value.as_object())
            .is_some_and(|map| !map.is_empty())
        {
            return;
        }
        let kinds = serde_json::json!({
            "player": {
                "label": "Action Die", "sides": 20, "count": 1, "keep": "all",
                "fill": "#c4922e", "rim": "#6d4c14", "ink": "#1a1206",
                "rim_width": 2, "pattern": "gold"
            },
            "enemy": {
                "label": "Enemy Die", "sides": 20, "count": 1, "keep": "all",
                "fill": "#121218", "rim": "#a0121c", "ink": "#f0c8c4",
                "rim_width": 3, "pattern": "obsidian"
            },
            "boss": {
                "label": "Boss Die", "sides": 20, "count": 2, "keep": "highest",
                "fill": "#0c0c10", "rim": "#C6A15A", "ink": "#f6e2a8",
                "rim_width": 4, "pattern": "obsidian"
            },
            "omen": {
                "label": "Red Die", "sides": 20, "count": 1, "keep": "all",
                "fill": "#c23a2e", "rim": "#5a1210", "ink": "#2a0c0a",
                "rim_width": 2, "pattern": "blood"
            },
            "pool": {
                "label": "Pool Die", "sides": 4, "count": 1, "keep": "all",
                "fill": "#E8DCC8", "rim": "#1B2838", "ink": "#1B2838",
                "rim_width": 2, "pattern": "bone"
            }
        });
        book.mechanics.insert("die_kinds".into(), kinds);
        self.dirty = true;
        self.seed_rules_rail();
        self.show_flash("Die looks added. Save to keep them.");
    }

    fn seed_ruling_drafts(&mut self) {
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter().find(|book| book.id == book_id) else {
            return;
        };
        let rows: Vec<_> = book
            .ruling_sections
            .iter()
            .map(|section| {
                (
                    section.id.clone(),
                    section.title.clone(),
                    section.sentence.clone(),
                )
            })
            .collect();
        for (id, title, sentence) in rows {
            let title_key = format!("ruling-title-{book_id}-{id}");
            let line_key = format!("ruling-line-{book_id}-{id}");
            self.drafts
                .entry(title_key)
                .or_insert_with(|| TextEdit::new(&title));
            self.drafts
                .entry(line_key)
                .or_insert_with(|| TextEdit::new(&sentence));
        }
    }

    pub fn rename_ruling_section(&mut self, id: &str, title: String) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let title = title.trim().chars().take(80).collect::<String>();
        if title.is_empty() {
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(section) = book
            .ruling_sections
            .iter_mut()
            .find(|section| section.id == id)
        else {
            return;
        };
        if section.title == title {
            return;
        }
        section.title = title;
        book.ruling_custom = true;
        self.dirty = true;
    }

    pub fn set_ruling_sentence(&mut self, id: &str, sentence: String) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let sentence = sentence.trim().chars().take(500).collect::<String>();
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(section) = book
            .ruling_sections
            .iter_mut()
            .find(|section| section.id == id)
        else {
            return;
        };
        if section.sentence == sentence {
            return;
        }
        section.sentence = sentence;
        book.ruling_custom = true;
        self.dirty = true;
    }

    pub fn move_ruling_section(&mut self, id: &str, delta: isize) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(index) = book
            .ruling_sections
            .iter()
            .position(|section| section.id == id)
        else {
            return;
        };
        let next = index as isize + delta;
        if next < 0 || next >= book.ruling_sections.len() as isize {
            return;
        }
        book.ruling_sections.swap(index, next as usize);
        book.ruling_custom = true;
        self.dirty = true;
    }

    pub fn add_ruling_section(&mut self) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let mut n = 1u32;
        let id = loop {
            let candidate = if n == 1 {
                "group".to_string()
            } else {
                format!("group-{n}")
            };
            if !book
                .ruling_sections
                .iter()
                .any(|section| section.id == candidate)
            {
                break candidate;
            }
            n += 1;
        };
        book.ruling_sections.push(RulingSection {
            id: id.clone(),
            title: "New group".into(),
            sentence: String::new(),
            fields: Vec::new(),
            runs: true,
        });
        book.ruling_custom = true;
        self.dirty = true;
        self.seed_ruling_drafts();
        self.show_flash("Group added.");
    }

    pub fn remove_ruling_section(&mut self, id: &str) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if book.ruling_sections.len() <= 1 {
            self.show_flash("Keep at least one group.");
            return;
        }
        let before = book.ruling_sections.len();
        book.ruling_sections.retain(|section| section.id != id);
        if book.ruling_sections.len() == before {
            return;
        }
        book.ruling_custom = true;
        self.dirty = true;
        self.show_flash("Group removed. Its values are listed under Other.");
    }

    pub fn move_ruling_field(&mut self, key: &str, to: &str) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if !book.ruling_sections.iter().any(|section| section.id == to) {
            return;
        }
        let existing = book.ruling_sections.iter().find_map(|section| {
            section
                .fields
                .iter()
                .find(|field| field.key == key)
                .cloned()
        });
        let inferred = book
            .mechanics
            .get(key)
            .map(|value| match value {
                serde_json::Value::Bool(_) => "bool",
                serde_json::Value::Number(_) => "int",
                serde_json::Value::Array(rows) if rows.iter().all(serde_json::Value::is_string) => {
                    "lines"
                }
                serde_json::Value::Object(map)
                    if !map.is_empty() && map.values().all(serde_json::Value::is_number) =>
                {
                    "map"
                }
                _ => "text",
            })
            .unwrap_or("text");
        let already = book
            .ruling_sections
            .iter()
            .find(|section| section.id == to)
            .is_some_and(|section| section.fields.iter().any(|field| field.key == key));
        if already {
            return;
        }
        for section in &mut book.ruling_sections {
            section.fields.retain(|field| field.key != key);
        }
        let field = existing.unwrap_or_else(|| {
            let words = key.replace('_', " ");
            let mut chars = words.chars();
            let label = match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => key.to_string(),
            };
            RulingField {
                key: key.to_string(),
                label,
                kind: inferred.to_string(),
            }
        });
        if let Some(section) = book
            .ruling_sections
            .iter_mut()
            .find(|section| section.id == to)
        {
            section.fields.push(field);
        }
        book.ruling_custom = true;
        self.dirty = true;
    }

    pub fn set_book_name(&mut self, name: String) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let trimmed = name.trim().to_string();
        if trimmed.is_empty() || trimmed.chars().count() > 80 {
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if book.name == trimmed {
            return;
        }
        book.name = trimmed;
        self.dirty = true;
    }

    pub fn open_rules_book(&mut self, id: &str) {
        let changed = self.book.as_deref() != Some(id);
        if changed && !self.keep_rules_draft() {
            return;
        }
        self.surface = Surface::Rules;
        self.book = Some(id.to_string());
        if changed {
            crate::chargen::leave(self);
            self.drafts.remove("chargen-library-pick");
            self.seed_rules_rail();
            self.designer.enter_book();
            self.pending_delete = None;
        }
        let chapter = self
            .books
            .iter()
            .find(|b| b.id == id)
            .and_then(|b| b.chapters.first().map(|c| c.id.clone()))
            .unwrap_or_default();
        self.open_chapter(&chapter);
        if let Some(tool) = self.design_pick.take() {
            self.open_design_tool(tool);
        }
    }

    fn keep_rules_draft(&mut self) -> bool {
        let Some(book) = self.open_book_doc() else {
            return true;
        };
        match self.rules_with_drafts(book) {
            Ok(draft) => {
                if let Some(stored) = self.books.iter_mut().find(|book| book.id == draft.id) {
                    *stored = draft;
                }
                true
            }
            Err(error) => {
                self.status = error;
                false
            }
        }
    }

    pub fn show_kit(&mut self) {
        self.enter_surface(Surface::Rules);
        self.rest_rules_nav();
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = true;
        if self.kit_kind.is_empty() {
            self.kit_kind = "items".into();
        }
        self.selection = Selection::None;
        self.card_slot = None;
        self.open_kit_kind(&self.kit_kind.clone());
        // The template detail comes first. The face designer is a step in from it.
        self.draft_mut("@kit.face").text.clear();
    }

    pub fn open_kit_kind(&mut self, kind: &str) {
        let allowed = self
            .open_book_doc()
            .map(|book| book.kit.has_kind(kind))
            .unwrap_or_else(|| RulesKit::KINDS.iter().any(|(id, _)| *id == kind));
        let kind = if allowed { kind } else { "items" };
        self.kit = true;
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.overview = false;
        self.kit_kind = kind.into();
        self.card_slot = None;
        self.ensure_kit_face(kind);
        let first = self
            .open_book_doc()
            .map(|book| book.kit.table(kind).keys().next().cloned())
            .flatten();
        self.selection = match (self.book.clone(), first) {
            (Some(book), Some(id)) => {
                let _ = book;
                Selection::KitEntry {
                    kind: kind.into(),
                    id,
                }
            }
            _ => Selection::None,
        };
        self.load_fields();
    }

    /// Ensure the open book has a card face for `kind` (Dicebound-quality defaults).
    pub fn ensure_kit_face(&mut self, kind: &str) {
        if !self.book_editable() {
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if book.kit.face_for(kind).is_some() {
            return;
        }
        let face = default_card_face(kind);
        book.kit.faces.insert(face.id.clone(), face);
        self.dirty = true;
    }

    pub fn select_card_slot(&mut self, id: &str) {
        self.card_slot = Some(id.to_string());
        let label = self
            .open_book_doc()
            .and_then(|book| book.kit.face_for(&self.kit_kind))
            .and_then(|face| face.slots.iter().find(|slot| slot.id == id))
            .map(|slot| slot.label.clone())
            .unwrap_or_default();
        self.draft_mut("card-slot-label").text = label;
    }

    pub fn nudge_card_slot(&mut self, dx: f32, dy: f32, dw: f32, dh: f32) {
        let kind = self.kit_kind.clone();
        let slot_id = self.card_slot.clone();
        let Some(slot_id) = slot_id else { return };
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(face) = book.kit.face_for_mut(&kind) else {
            return;
        };
        let Some(slot) = face.slots.iter_mut().find(|slot| slot.id == slot_id) else {
            return;
        };
        slot.x = (slot.x + dx).clamp(0.0, 0.95);
        slot.y = (slot.y + dy).clamp(0.0, 0.95);
        slot.w = (slot.w + dw).clamp(0.08, 1.0 - slot.x);
        slot.h = (slot.h + dh).clamp(0.04, 1.0 - slot.y);
        self.dirty = true;
    }

    /// Set one edge of the selected slot exactly, as a percentage of the card.
    pub fn set_card_slot_geom(&mut self, field: &str, percent: i64) {
        let kind = self.kit_kind.clone();
        let Some(slot_id) = self.card_slot.clone() else {
            return;
        };
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(face) = book.kit.face_for_mut(&kind) else {
            return;
        };
        let Some(slot) = face.slots.iter_mut().find(|slot| slot.id == slot_id) else {
            return;
        };
        let value = (percent as f32 / 100.0).clamp(0.0, 1.0);
        match field {
            "x" => slot.x = value.min(0.95),
            "y" => slot.y = value.min(0.95),
            "w" => slot.w = value.clamp(0.08, 1.0),
            "h" => slot.h = value.clamp(0.04, 1.0),
            _ => return,
        }
        slot.w = slot.w.min(1.0 - slot.x).max(0.08_f32.min(1.0 - slot.x));
        slot.h = slot.h.min(1.0 - slot.y).max(0.04_f32.min(1.0 - slot.y));
        self.dirty = true;
    }

    /// Resize the card the open kind is drawn on (design points).
    pub fn set_card_face_size(&mut self, width: Option<i64>, height: Option<i64>) {
        let kind = self.kit_kind.clone();
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(face) = book.kit.face_for_mut(&kind) else {
            return;
        };
        if let Some(w) = width {
            face.w = w.clamp(120, 800) as f32;
        }
        if let Some(h) = height {
            face.h = h.clamp(120, 1000) as f32;
        }
        self.dirty = true;
    }

    pub fn set_card_slot_bind(&mut self, bind: &str) {
        let kind = self.kit_kind.clone();
        let slot_id = self.card_slot.clone();
        let Some(slot_id) = slot_id else { return };
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(face) = book.kit.face_for_mut(&kind) else {
            return;
        };
        let Some(slot) = face.slots.iter_mut().find(|slot| slot.id == slot_id) else {
            return;
        };
        slot.bind = bind.to_string();
        self.dirty = true;
    }

    /// Rename the slot's caption. The bind, which is what the face paints, stays.
    pub fn set_card_slot_label(&mut self, label: &str) {
        let trimmed: String = label.trim().chars().take(40).collect();
        if trimmed.is_empty() {
            return;
        }
        let kind = self.kit_kind.clone();
        let slot_id = self.card_slot.clone();
        let Some(slot_id) = slot_id else { return };
        let updated = {
            let Some(book) = self
                .books
                .iter_mut()
                .find(|book| Some(&book.id) == self.book.as_ref())
            else {
                return;
            };
            let Some(face) = book.kit.face_for_mut(&kind) else {
                return;
            };
            let Some(slot) = face.slots.iter_mut().find(|slot| slot.id == slot_id) else {
                return;
            };
            slot.label = trimmed.clone();
            true
        };
        if updated {
            self.draft_mut("card-slot-label").text = trimmed;
            self.dirty = true;
        }
    }

    pub fn add_card_slot(&mut self, catalog_id: &str) {
        let kind = self.kit_kind.clone();
        self.ensure_kit_face(&kind);
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(face) = book.kit.face_for_mut(&kind) else {
            return;
        };
        let Some((id, label, bind, w, h)) = card_slot_catalog()
            .into_iter()
            .find(|(id, _, _, _, _)| *id == catalog_id)
        else {
            return;
        };
        if face.slots.iter().any(|slot| slot.id == id) {
            self.card_slot = Some(id.to_string());
            return;
        }
        let y = face
            .slots
            .iter()
            .map(|slot| slot.y + slot.h)
            .fold(0.06_f32, f32::max)
            .min(0.85);
        face.slots.push(CardSlot {
            id: id.to_string(),
            label: label.to_string(),
            bind: bind.to_string(),
            x: 0.08,
            y,
            w,
            h,
        });
        self.card_slot = Some(id.to_string());
        self.dirty = true;
    }

    pub fn remove_card_slot(&mut self) {
        let kind = self.kit_kind.clone();
        let slot_id = self.card_slot.clone();
        let Some(slot_id) = slot_id else { return };
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let Some(face) = book.kit.face_for_mut(&kind) else {
            return;
        };
        face.slots.retain(|slot| slot.id != slot_id);
        self.card_slot = None;
        self.dirty = true;
    }

    pub fn reset_card_face(&mut self) {
        let kind = self.kit_kind.clone();
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let face = default_card_face(&kind);
        book.kit.faces.insert(face.id.clone(), face);
        self.card_slot = None;
        self.dirty = true;
        self.show_flash("Card layout restored.");
    }

    pub fn select_kit_entry(&mut self, kind: &str, id: &str) {
        self.kit = true;
        self.kit_kind = kind.into();
        self.selection = Selection::KitEntry {
            kind: kind.into(),
            id: id.into(),
        };
        self.load_fields();
    }

    pub fn add_kit_entry(&mut self) {
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let kind = self.kit_kind.clone();
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        let base = format!("new-{}", kind.trim_end_matches('s'));
        let mut n = 1u32;
        let id = loop {
            let candidate = if n == 1 {
                base.clone()
            } else {
                format!("{base}-{n}")
            };
            if !book.kit.table(&kind).contains_key(&candidate) {
                break candidate;
            }
            n += 1;
        };
        let label = book.kit.kind_label(&kind);
        let editor = book.kit.kind_editor(&kind);
        let fields = book.kit.kind_fields(&kind);
        let mut row = serde_json::json!({
            "id": id,
            "name": format!("New {label}"),
        });
        match editor.as_str() {
            "enemies" => {
                row["hp"] = 8.into();
                if book.family == "storyteller" {
                    row["pool"] = 4.into();
                    row["soak"] = 1.into();
                } else {
                    row["ac"] = 12.into();
                    row["damage"] = "1d6".into();
                }
            }
            "tokens" => {
                row["type"] = "token".into();
            }
            "items" => {
                row["kind"] = "tool".into();
            }
            _ => {
                for field in &fields {
                    if matches!(field.as_str(), "art" | "notes" | "name" | "id") {
                        continue;
                    }
                    if row.get(field).is_none() {
                        row[field] = "".into();
                    }
                }
            }
        }
        book.kit.table_mut(&kind).insert(id.clone(), row);
        self.dirty = true;
        self.select_kit_entry(&kind, &id);
        self.status = "Added. Save the ruleset.".into();
    }

    pub fn remove_kit_entry(&mut self, kind: &str, id: &str) {
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        book.kit.table_mut(kind).remove(id);
        self.dirty = true;
        if matches!(&self.selection, Selection::KitEntry { kind: k, id: i } if k == kind && i == id)
        {
            self.open_kit_kind(kind);
        }
    }

    pub fn duplicate_kit_entry(&mut self) {
        let Selection::KitEntry { kind, id } = self.selection.clone() else {
            return;
        };
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        let Some(row) = book.kit.table(&kind).get(&id).cloned() else {
            return;
        };
        let new_id = free_kit_table_id(book.kit.table(&kind), &format!("{id}-copy"));
        let mut row = row;
        if let Some(obj) = row.as_object_mut() {
            obj.insert("id".into(), new_id.clone().into());
            if let Some(name) = obj.get("name").and_then(|v| v.as_str()) {
                obj.insert("name".into(), format!("{name} copy").into());
            }
        }
        book.kit.table_mut(&kind).insert(new_id.clone(), row);
        self.dirty = true;
        self.select_kit_entry(&kind, &new_id);
        self.show_flash("Duplicated template.");
    }

    pub fn rename_kit_entry_id(&mut self) {
        let Selection::KitEntry { kind, id } = self.selection.clone() else {
            return;
        };
        let new_id = self
            .drafts
            .get("kit-entry-id")
            .map(|edit| edit.text.trim().to_string())
            .unwrap_or_default();
        if new_id == id {
            return;
        }
        if !valid_kit_entry_id(&new_id) {
            self.show_flash("Id must be a short slug: a-z, 0-9, hyphens.");
            return;
        }
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        if book.kit.table(&kind).contains_key(&new_id) {
            self.show_flash("That id is already in this library.");
            return;
        }
        let Some(mut row) = book.kit.table_mut(&kind).remove(&id) else {
            return;
        };
        if let Some(obj) = row.as_object_mut() {
            obj.insert("id".into(), new_id.clone().into());
        }
        book.kit.table_mut(&kind).insert(new_id.clone(), row);
        self.dirty = true;
        self.selection = Selection::KitEntry { kind, id: new_id };
        self.load_fields();
        self.show_flash("Renamed template id.");
    }

    pub fn kit_filter_matches(&self, id: &str, label: &str) -> bool {
        let needle = self.kit_filter.text.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return true;
        }
        id.to_ascii_lowercase().contains(&needle) || label.to_ascii_lowercase().contains(&needle)
    }

    /// Add a custom kit library (Spells, Species, …) to the open ruleset.
    pub fn add_kit_kind(&mut self, id: &str, label: &str) {
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        let kid = slug(id);
        if kid.is_empty() {
            self.show_flash("Give the library a short id.");
            return;
        }
        if book.kit.has_kind(&kid) {
            self.open_kit_kind(&kid);
            return;
        }
        let mut specs = book.kit.kind_specs();
        let title = if label.trim().is_empty() {
            kid.replace('-', " ")
        } else {
            label.trim().to_string()
        };
        specs.push(KitKindSpec {
            id: kid.clone(),
            label: title,
            editor: "generic".into(),
            fields: vec![
                "summary".into(),
                "text".into(),
                "tags".into(),
                "notes".into(),
                "art".into(),
            ],
            builtin: false,
        });
        book.kit.kinds = specs;
        book.kit.tables.entry(kid.clone()).or_default();
        self.dirty = true;
        self.open_kit_kind(&kid);
        self.show_flash("Library added. Save the ruleset.");
    }

    pub fn remove_kit_kind(&mut self, kind: &str) {
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        if RulesKit::KINDS.iter().any(|(id, _)| *id == kind) {
            self.show_flash("Built-in libraries stay on the kit.");
            return;
        }
        let mut specs = book.kit.kind_specs();
        specs.retain(|spec| spec.id != kind);
        book.kit.kinds = specs;
        book.kit.tables.remove(kind);
        book.kit.faces.retain(|_, face| face.kind != kind);
        self.dirty = true;
        self.open_kit_kind("items");
        self.show_flash("Library removed.");
    }

    /// Append an interactive step on the open puzzle template.
    pub fn add_kit_puzzle_element(&mut self) {
        let mut elements = self.kit_puzzle_elements();
        let n = elements.len() + 1;
        elements.push(serde_json::json!({
            "id": format!("step-{n}"),
            "label": format!("Step {n}"),
            "kind": "action",
            "detail": "",
            "on_success": "",
            "on_fail": "",
        }));
        self.write_kit_puzzle_elements(elements);
        self.seed_kit_puzzle_element_drafts();
        self.show_flash("Puzzle step added.");
    }

    pub fn remove_kit_puzzle_element(&mut self, index: usize) {
        let mut elements = self.kit_puzzle_elements();
        if index >= elements.len() {
            return;
        }
        elements.remove(index);
        self.write_kit_puzzle_elements(elements);
        self.seed_kit_puzzle_element_drafts();
        self.show_flash("Puzzle step removed.");
    }

    pub fn set_kit_puzzle_element_field(&mut self, index: usize, field: &str, value: &str) {
        let mut elements = self.kit_puzzle_elements();
        let Some(entry) = elements.get_mut(index).and_then(|row| row.as_object_mut()) else {
            return;
        };
        let trimmed = value.trim();
        if field == "kind" {
            let kind = match trimmed {
                "check" | "item" | "speak" | "examine" => trimmed,
                _ => "action",
            };
            entry.insert("kind".into(), kind.into());
        } else if matches!(field, "label" | "detail" | "on_success" | "on_fail" | "id") {
            entry.insert(field.into(), trimmed.into());
        } else {
            return;
        }
        // Keep pe.* TextEdits intact so typing does not lose focus mid-edit.
        self.write_kit_puzzle_elements(elements);
    }

    fn kit_puzzle_elements(&self) -> Vec<serde_json::Value> {
        let raw = self
            .drafts
            .get("elements")
            .map(|edit| edit.text.as_str())
            .unwrap_or("[]");
        match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(serde_json::Value::Array(rows)) => rows,
            _ => Vec::new(),
        }
    }

    fn write_kit_puzzle_elements(&mut self, elements: Vec<serde_json::Value>) {
        let text = serde_json::to_string_pretty(&serde_json::Value::Array(elements))
            .unwrap_or_else(|_| "[]".into());
        self.drafts.insert("elements".into(), TextEdit::new(&text));
        self.commit_selection();
    }

    fn seed_kit_puzzle_element_drafts(&mut self) {
        self.drafts.retain(|key, _| !key.starts_with("pe."));
        for (index, row) in self.kit_puzzle_elements().into_iter().enumerate() {
            let obj = row.as_object();
            for field in ["label", "detail", "on_success", "on_fail"] {
                let value = obj
                    .and_then(|map| map.get(field))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                self.drafts
                    .insert(format!("pe.{index}.{field}"), TextEdit::new(value));
            }
        }
    }

    /// Append a Dicebound-style card ability (cost / check / effects).
    pub fn add_kit_ability(&mut self) {
        let mut abilities = self.kit_abilities();
        let n = abilities.len() + 1;
        if self
            .open_book_doc()
            .is_some_and(|book| book.family == "storyteller")
        {
            abilities.push(serde_json::json!({
                "name": format!("ability_{n}"),
                "check": {"ability": "Strength+Brawl"},
            }));
        } else {
            abilities.push(serde_json::json!({
                "name": format!("ability_{n}"),
                "cost": {"Brawn": 1},
                "effect": {"damage": "1d4"},
            }));
        }
        self.write_kit_abilities(abilities);
        self.seed_kit_ability_drafts();
        self.show_flash("Ability added.");
    }

    pub fn remove_kit_ability(&mut self, index: usize) {
        let mut abilities = self.kit_abilities();
        if index >= abilities.len() {
            return;
        }
        abilities.remove(index);
        self.write_kit_abilities(abilities);
        self.seed_kit_ability_drafts();
        self.show_flash("Ability removed.");
    }

    pub fn set_kit_ability_field(&mut self, index: usize, field: &str, value: &str) {
        let mut abilities = self.kit_abilities();
        let Some(entry) = abilities.get_mut(index).and_then(|row| row.as_object_mut()) else {
            return;
        };
        let trimmed = value.trim();
        match field {
            "name" => {
                entry.insert("name".into(), trimmed.into());
            }
            "label" => {
                if trimmed.is_empty() {
                    entry.remove("label");
                } else {
                    entry.insert("label".into(), trimmed.into());
                }
            }
            "cost" => {
                let cost = parse_tag_map(trimmed);
                if cost.is_empty() {
                    entry.remove("cost");
                } else {
                    entry.insert("cost".into(), serde_json::Value::Object(cost));
                }
            }
            "check_ability" | "check_dc" | "check_partial" | "check_tag" => {
                let mut check = entry
                    .get("check")
                    .and_then(|v| v.as_object())
                    .cloned()
                    .unwrap_or_default();
                let key = field.trim_start_matches("check_");
                if trimmed.is_empty() {
                    check.remove(key);
                } else if key == "dc" || key == "partial" {
                    if let Ok(n) = trimmed.parse::<i64>() {
                        check.insert(key.into(), n.into());
                    }
                } else {
                    check.insert(key.into(), trimmed.into());
                }
                let empty = check
                    .get("ability")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .is_empty()
                    && check.get("dc").is_none();
                if empty {
                    entry.remove("check");
                } else {
                    entry.insert("check".into(), serde_json::Value::Object(check));
                }
            }
            "damage" | "status" | "status_rounds" | "sanity" | "heal" | "journal" | "condition" => {
                patch_effect_field(entry, "effect", field, trimmed);
            }
            "partial_damage" | "partial_status" | "partial_journal" => {
                let key = field.trim_start_matches("partial_");
                patch_effect_field(entry, "partial_effect", key, trimmed);
            }
            "fail_damage" | "fail_status" | "fail_journal" | "fail_sanity" => {
                let key = field.trim_start_matches("fail_");
                patch_effect_field(entry, "fail_effect", key, trimmed);
            }
            "grant" | "learn" => {
                patch_effect_list_field(entry, "effect", field, trimmed);
            }
            "extra_effect" => {
                if trimmed.is_empty() {
                    // leave structured keys; clear only freeform extras later
                } else if let Ok(serde_json::Value::Object(extra)) =
                    serde_json::from_str::<serde_json::Value>(trimmed)
                {
                    let mut effect = entry
                        .get("effect")
                        .and_then(|v| v.as_object())
                        .cloned()
                        .unwrap_or_default();
                    for (key, value) in extra {
                        if KIT_EFFECT_SCALAR_KEYS.contains(&key.as_str())
                            || KIT_EFFECT_EXTRA_KEYS.contains(&key.as_str())
                        {
                            continue;
                        }
                        effect.insert(key, value);
                    }
                    entry.insert("effect".into(), serde_json::Value::Object(effect));
                }
            }
            _ => return,
        }
        self.write_kit_abilities(abilities);
    }

    pub(crate) fn kit_abilities(&self) -> Vec<serde_json::Value> {
        let raw = self
            .drafts
            .get("abilities")
            .map(|edit| edit.text.as_str())
            .unwrap_or("[]");
        match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(serde_json::Value::Array(rows)) => rows,
            _ => Vec::new(),
        }
    }

    fn write_kit_abilities(&mut self, abilities: Vec<serde_json::Value>) {
        let text = serde_json::to_string_pretty(&serde_json::Value::Array(abilities))
            .unwrap_or_else(|_| "[]".into());
        self.drafts.insert("abilities".into(), TextEdit::new(&text));
        self.commit_selection();
    }

    fn seed_kit_ability_drafts(&mut self) {
        self.drafts.retain(|key, _| !key.starts_with("ab."));
        for (index, row) in self.kit_abilities().into_iter().enumerate() {
            let obj = row.as_object();
            let name = obj
                .and_then(|m| m.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            self.drafts
                .insert(format!("ab.{index}.name"), TextEdit::new(name));
            let label = obj
                .and_then(|m| m.get("label"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            self.drafts
                .insert(format!("ab.{index}.label"), TextEdit::new(label));
            let cost = obj
                .and_then(|m| m.get("cost"))
                .map(format_tag_map)
                .unwrap_or_default();
            self.drafts
                .insert(format!("ab.{index}.cost"), TextEdit::new(&cost));
            let check = obj.and_then(|m| m.get("check")).and_then(|v| v.as_object());
            self.drafts.insert(
                format!("ab.{index}.check_ability"),
                TextEdit::new(
                    check
                        .and_then(|m| m.get("ability"))
                        .and_then(|v| v.as_str())
                        .unwrap_or(""),
                ),
            );
            self.drafts.insert(
                format!("ab.{index}.check_dc"),
                TextEdit::new(
                    check
                        .and_then(|m| m.get("dc"))
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                ),
            );
            self.drafts.insert(
                format!("ab.{index}.check_partial"),
                TextEdit::new(
                    check
                        .and_then(|m| m.get("partial"))
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                ),
            );
            self.drafts.insert(
                format!("ab.{index}.check_tag"),
                TextEdit::new(
                    check
                        .and_then(|m| m.get("tag"))
                        .and_then(|v| v.as_str())
                        .unwrap_or(""),
                ),
            );
            let effect = obj
                .and_then(|m| m.get("effect"))
                .and_then(|v| v.as_object());
            for field in KIT_EFFECT_SCALAR_KEYS {
                let value = effect
                    .and_then(|m| m.get(*field))
                    .map(|v| match v {
                        serde_json::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                self.drafts
                    .insert(format!("ab.{index}.{field}"), TextEdit::new(&value));
            }
            for field in KIT_EFFECT_EXTRA_KEYS {
                let value = effect
                    .and_then(|m| m.get(*field))
                    .map(format_id_list)
                    .unwrap_or_default();
                self.drafts
                    .insert(format!("ab.{index}.{field}"), TextEdit::new(&value));
            }
            let mut extras = serde_json::Map::new();
            if let Some(effect) = effect {
                for (key, value) in effect {
                    if KIT_EFFECT_SCALAR_KEYS.contains(&key.as_str())
                        || KIT_EFFECT_EXTRA_KEYS.contains(&key.as_str())
                    {
                        continue;
                    }
                    extras.insert(key.clone(), value.clone());
                }
            }
            let extra_text = if extras.is_empty() {
                String::new()
            } else {
                serde_json::to_string_pretty(&serde_json::Value::Object(extras)).unwrap_or_default()
            };
            self.drafts.insert(
                format!("ab.{index}.extra_effect"),
                TextEdit::new(&extra_text),
            );
            let partial = obj
                .and_then(|m| m.get("partial_effect"))
                .and_then(|v| v.as_object());
            for field in ["damage", "status", "journal"] {
                let value = partial
                    .and_then(|m| m.get(field))
                    .map(|v| match v {
                        serde_json::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                self.drafts
                    .insert(format!("ab.{index}.partial_{field}"), TextEdit::new(&value));
            }
            let fail = obj
                .and_then(|m| m.get("fail_effect"))
                .and_then(|v| v.as_object());
            for field in ["damage", "status", "journal", "sanity"] {
                let value = fail
                    .and_then(|m| m.get(field))
                    .map(|v| match v {
                        serde_json::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                self.drafts
                    .insert(format!("ab.{index}.fail_{field}"), TextEdit::new(&value));
            }
        }
    }

    pub(crate) fn kit_plays(&self) -> Vec<serde_json::Value> {
        let raw = self
            .drafts
            .get("plays")
            .map(|edit| edit.text.as_str())
            .unwrap_or("[]");
        match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(serde_json::Value::Array(rows)) => rows,
            _ => Vec::new(),
        }
    }

    fn write_kit_plays(&mut self, rows: Vec<serde_json::Value>) {
        let text = if rows.is_empty() {
            String::new()
        } else {
            serde_json::to_string_pretty(&serde_json::Value::Array(rows)).unwrap_or_default()
        };
        self.drafts.insert("plays".into(), TextEdit::new(&text));
        self.commit_selection();
    }

    /// A token's plays as one draft per field (`pl.0.name`, `pl.0.cost`, `pl.0.effect`).
    pub fn seed_kit_play_drafts(&mut self) {
        self.drafts.retain(|key, _| !key.starts_with("pl."));
        for (index, row) in self.kit_plays().into_iter().enumerate() {
            for field in ["name", "cost", "effect", "target"] {
                if matches!(field, "cost" | "effect")
                    && row.get(field).is_some_and(|value| value.is_object())
                {
                    continue;
                }
                let value = row
                    .get(field)
                    .and_then(|value| value.as_str())
                    .or_else(|| {
                        (field == "target")
                            .then(|| row.pointer("/effect/target"))
                            .flatten()
                            .and_then(|value| value.as_str())
                    })
                    .unwrap_or("");
                self.drafts
                    .insert(format!("pl.{index}.{field}"), TextEdit::new(value));
            }
        }
    }

    pub fn add_kit_play(&mut self) {
        let mut rows = self.kit_plays();
        let row = if self.blank_authoring() {
            serde_json::json!({"name": format!("Play {}", rows.len() + 1)})
        } else {
            serde_json::json!({"name": format!("Play {}", rows.len() + 1), "cost": "", "effect": ""})
        };
        rows.push(row);
        self.write_kit_plays(rows);
        self.seed_kit_play_drafts();
    }

    pub fn remove_kit_play(&mut self, index: usize) {
        let mut rows = self.kit_plays();
        if index < rows.len() {
            rows.remove(index);
            self.write_kit_plays(rows);
            self.seed_kit_play_drafts();
        }
    }

    pub fn kit_play_is_versioned(&self, index: usize) -> bool {
        self.kit_plays()
            .get(index)
            .and_then(|row| row.pointer("/effect/operation"))
            .is_some()
    }

    pub fn set_kit_play_spend(&mut self, index: usize, resource: &str, amount: i64) {
        if !self.blank_authoring() || resource.is_empty() || amount <= 0 {
            return;
        }
        let mut rows = self.kit_plays();
        let Some(obj) = rows.get_mut(index).and_then(|row| row.as_object_mut()) else {
            return;
        };
        obj.insert(
            "cost".into(),
            serde_json::json!({"resource": resource, "amount": amount}),
        );
        self.write_kit_plays(rows);
    }

    pub fn set_kit_play_operation(&mut self, index: usize, operation: &str) {
        if !self.blank_authoring()
            || !crate::procedure_ui::catalogued_operations().contains(&operation)
        {
            return;
        }
        let mut rows = self.kit_plays();
        let Some(obj) = rows.get_mut(index).and_then(|row| row.as_object_mut()) else {
            return;
        };
        let target = obj
            .get("target")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let amount = obj
            .get("effect")
            .and_then(|effect| effect.get("amount"))
            .and_then(|value| value.as_i64())
            .unwrap_or(0);
        obj.insert(
            "effect".into(),
            serde_json::json!({"operation": operation, "target": target, "amount": amount}),
        );
        self.write_kit_plays(rows);
    }

    pub fn set_kit_play_field(&mut self, index: usize, field: &str, value: &str) {
        if !matches!(field, "name" | "cost" | "effect" | "target") {
            return;
        }
        if self.blank_authoring() && matches!(field, "cost" | "effect") {
            self.status = "A blank ruleset stores a resource and an operation, not prose.".into();
            return;
        }
        let mut rows = self.kit_plays();
        let Some(obj) = rows.get_mut(index).and_then(|row| row.as_object_mut()) else {
            return;
        };
        let text = value.trim();
        if field == "target" {
            obj.insert("target".into(), text.into());
            if let Some(effect) = obj
                .get_mut("effect")
                .and_then(|effect| effect.as_object_mut())
            {
                if effect.contains_key("operation") {
                    effect.insert("target".into(), text.into());
                }
            }
        } else if obj.get(field).is_some_and(|current| current.is_object()) {
            return;
        } else {
            obj.insert(field.into(), text.into());
        }
        self.write_kit_plays(rows);
    }

    /// The pickup effect of an item as one draft per field (`fx.damage`, `fx.heal`, ...).
    fn seed_kit_effect_drafts(&mut self) {
        self.drafts.retain(|key, _| !key.starts_with("fx."));
        let effect = self
            .drafts
            .get("effect")
            .and_then(|edit| serde_json::from_str::<serde_json::Value>(&edit.text).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        for field in KIT_EFFECT_SCALAR_KEYS {
            let value = effect
                .get(*field)
                .map(|v| match v {
                    serde_json::Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .unwrap_or_default();
            self.drafts
                .insert(format!("fx.{field}"), TextEdit::new(&value));
        }
        for field in KIT_EFFECT_EXTRA_KEYS {
            let value = effect.get(*field).map(format_id_list).unwrap_or_default();
            self.drafts
                .insert(format!("fx.{field}"), TextEdit::new(&value));
        }
    }

    /// Set one field of the open item's pickup effect.
    pub fn set_kit_effect_field(&mut self, field: &str, value: &str) {
        let effect = self
            .drafts
            .get("effect")
            .and_then(|edit| serde_json::from_str::<serde_json::Value>(&edit.text).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        let mut holder = serde_json::Map::new();
        holder.insert("effect".into(), serde_json::Value::Object(effect));
        let trimmed = value.trim();
        match field {
            "grant" | "learn" => patch_effect_list_field(&mut holder, "effect", field, trimmed),
            f if KIT_EFFECT_SCALAR_KEYS.contains(&f) => {
                patch_effect_field(&mut holder, "effect", field, trimmed)
            }
            _ => return,
        }
        let text = holder
            .get("effect")
            .map(|v| serde_json::to_string_pretty(v).unwrap_or_default())
            .unwrap_or_default();
        self.drafts.insert("effect".into(), TextEdit::new(&text));
        self.commit_selection();
    }

    pub fn set_kit_tag_map_field(&mut self, field: &str, value: &str) {
        if !matches!(field, "resist" | "vuln") {
            return;
        }
        let map = parse_tag_map(value.trim());
        let text = if map.is_empty() {
            String::new()
        } else {
            serde_json::to_string_pretty(&serde_json::Value::Object(map)).unwrap_or_default()
        };
        self.drafts.insert(field.into(), TextEdit::new(&text));
        self.commit_selection();
    }

    pub fn add_kit_attack_row(&mut self) {
        let mut rows = self.kit_attack_table();
        rows.push(serde_json::json!({
            "band": "2-12",
            "name": "Strike",
            "damage": "1d6",
            "line": "",
        }));
        self.write_kit_attack_table(rows);
        self.seed_kit_enemy_drafts();
        self.show_flash("Attack band added.");
    }

    pub fn remove_kit_attack_row(&mut self, index: usize) {
        let mut rows = self.kit_attack_table();
        if index >= rows.len() {
            return;
        }
        rows.remove(index);
        self.write_kit_attack_table(rows);
        self.seed_kit_enemy_drafts();
    }

    pub fn set_kit_attack_field(&mut self, index: usize, field: &str, value: &str) {
        let mut rows = self.kit_attack_table();
        let Some(entry) = rows.get_mut(index).and_then(|row| row.as_object_mut()) else {
            return;
        };
        let trimmed = value.trim();
        match field {
            "band" | "name" | "damage" | "line" => {
                entry.insert(field.into(), trimmed.into());
            }
            "sanity" => {
                if trimmed.is_empty() {
                    entry.remove("sanity");
                } else if let Ok(n) = trimmed.parse::<i64>() {
                    entry.insert("sanity".into(), n.into());
                }
            }
            _ => return,
        }
        self.write_kit_attack_table(rows);
    }

    fn kit_attack_table(&self) -> Vec<serde_json::Value> {
        let raw = self
            .drafts
            .get("attack_table")
            .map(|edit| edit.text.as_str())
            .unwrap_or("[]");
        match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(serde_json::Value::Array(rows)) => rows,
            _ => Vec::new(),
        }
    }

    fn write_kit_attack_table(&mut self, rows: Vec<serde_json::Value>) {
        let text = if rows.is_empty() {
            String::new()
        } else {
            serde_json::to_string_pretty(&serde_json::Value::Array(rows))
                .unwrap_or_else(|_| "[]".into())
        };
        self.drafts
            .insert("attack_table".into(), TextEdit::new(&text));
        self.commit_selection();
    }

    pub fn add_kit_weak_point(&mut self) {
        let mut rows = self.kit_weak_points();
        let n = rows.len() + 1;
        rows.push(serde_json::json!({
            "id": format!("mark-{n}"),
            "name": format!("weak point {n}"),
            "hint": "",
            "ac_mod": -2,
            "vuln": {},
        }));
        self.write_kit_weak_points(rows);
        self.seed_kit_enemy_drafts();
        self.show_flash("Weak point added.");
    }

    pub fn remove_kit_weak_point(&mut self, index: usize) {
        let mut rows = self.kit_weak_points();
        if index >= rows.len() {
            return;
        }
        rows.remove(index);
        self.write_kit_weak_points(rows);
        self.seed_kit_enemy_drafts();
    }

    pub fn set_kit_weak_point_field(&mut self, index: usize, field: &str, value: &str) {
        let mut rows = self.kit_weak_points();
        let Some(entry) = rows.get_mut(index).and_then(|row| row.as_object_mut()) else {
            return;
        };
        let trimmed = value.trim();
        match field {
            "id" | "name" | "hint" => {
                entry.insert(field.into(), trimmed.into());
            }
            "ac_mod" => {
                if let Ok(n) = trimmed.parse::<i64>() {
                    entry.insert("ac_mod".into(), n.into());
                } else if trimmed.is_empty() {
                    entry.insert("ac_mod".into(), 0.into());
                }
            }
            "vuln" => {
                let map = parse_tag_map(trimmed);
                if map.is_empty() {
                    entry.remove("vuln");
                } else {
                    entry.insert("vuln".into(), serde_json::Value::Object(map));
                }
            }
            "on_hit_status" => {
                if trimmed.is_empty() {
                    entry.remove("on_hit");
                } else {
                    entry.insert("on_hit".into(), serde_json::json!({ "status": trimmed }));
                }
            }
            _ => return,
        }
        self.write_kit_weak_points(rows);
    }

    fn kit_weak_points(&self) -> Vec<serde_json::Value> {
        let raw = self
            .drafts
            .get("weak_points")
            .map(|edit| edit.text.as_str())
            .unwrap_or("[]");
        match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(serde_json::Value::Array(rows)) => rows,
            _ => Vec::new(),
        }
    }

    fn write_kit_weak_points(&mut self, rows: Vec<serde_json::Value>) {
        let text = if rows.is_empty() {
            String::new()
        } else {
            serde_json::to_string_pretty(&serde_json::Value::Array(rows))
                .unwrap_or_else(|_| "[]".into())
        };
        self.drafts
            .insert("weak_points".into(), TextEdit::new(&text));
        self.commit_selection();
    }

    fn seed_kit_enemy_drafts(&mut self) {
        self.drafts
            .retain(|key, _| !key.starts_with("at.") && !key.starts_with("wp."));
        if self
            .open_book_doc()
            .is_some_and(|book| book.family == "storyteller")
        {
            for field in ["pool", "soak"] {
                self.drafts
                    .entry(field.to_string())
                    .or_insert_with(|| TextEdit::new("0"));
            }
        }
        for field in ["resist", "vuln"] {
            let text = self
                .drafts
                .get(field)
                .map(|edit| edit.text.clone())
                .unwrap_or_default();
            let pretty = match serde_json::from_str::<serde_json::Value>(&text) {
                Ok(serde_json::Value::Object(map)) => {
                    format_tag_map(&serde_json::Value::Object(map))
                }
                _ => text,
            };
            self.drafts
                .insert(format!("er.{field}"), TextEdit::new(&pretty));
        }
        for (index, row) in self.kit_attack_table().into_iter().enumerate() {
            let obj = row.as_object();
            for field in ["band", "name", "damage", "line"] {
                let value = obj
                    .and_then(|m| m.get(field))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                self.drafts
                    .insert(format!("at.{index}.{field}"), TextEdit::new(value));
            }
            let sanity = obj
                .and_then(|m| m.get("sanity"))
                .map(|v| v.to_string())
                .unwrap_or_default();
            self.drafts
                .insert(format!("at.{index}.sanity"), TextEdit::new(&sanity));
        }
        for (index, row) in self.kit_weak_points().into_iter().enumerate() {
            let obj = row.as_object();
            for field in ["id", "name", "hint"] {
                let value = obj
                    .and_then(|m| m.get(field))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                self.drafts
                    .insert(format!("wp.{index}.{field}"), TextEdit::new(value));
            }
            let ac = obj
                .and_then(|m| m.get("ac_mod"))
                .map(|v| v.to_string())
                .unwrap_or_else(|| "0".into());
            self.drafts
                .insert(format!("wp.{index}.ac_mod"), TextEdit::new(&ac));
            let vuln = obj
                .and_then(|m| m.get("vuln"))
                .map(format_tag_map)
                .unwrap_or_default();
            self.drafts
                .insert(format!("wp.{index}.vuln"), TextEdit::new(&vuln));
            let status = obj
                .and_then(|m| m.get("on_hit"))
                .and_then(|v| v.get("status"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            self.drafts
                .insert(format!("wp.{index}.on_hit_status"), TextEdit::new(status));
        }
    }

    pub fn open_chapter(&mut self, id: &str) {
        if self
            .pending_delete
            .as_deref()
            .is_some_and(|key| key.starts_with("remove-chapter:"))
        {
            self.pending_delete = None;
        }
        self.editor_menu.clear();
        self.rest_rules_nav();
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.chapter = id.to_string();
        let entry = self
            .open_book_doc()
            .and_then(|b| b.chapters.iter().find(|c| c.id == id))
            .and_then(|c| c.entries.first().map(|e| e.id.clone()));
        self.selection = match (self.book.clone(), entry) {
            (Some(book), Some(entry)) => Selection::Entry {
                book,
                chapter: id.to_string(),
                id: entry,
            },
            _ => Selection::None,
        };
        self.draft_mut("@rules.focus").text = "book".into();
        if !self.drafts.contains_key("@book.find") {
            self.drafts.insert("@book.find".into(), TextEdit::new(""));
        }
        let title = self
            .current_chapter()
            .map(|chapter| chapter.title.clone())
            .unwrap_or_default();
        self.draft_mut("@book.chapter-title").text = title;
        self.load_fields();
    }

    pub fn select_screen_face(&mut self, face: DeskFace) {
        if self.designer.face != face {
            self.designer.face = face;
            self.designer.tab.clear();
            self.designer.hover = None;
            self.selection = Selection::None;
        }
    }

    pub fn select_screen_tab(&mut self, zone: &str) {
        self.designer.tab = zone.into();
    }

    pub fn select_screen_block(&mut self, face: DeskFace, id: &str) {
        self.overview = false;
        self.screens = true;
        self.engine = false;
        self.selection = Selection::ScreenBlock {
            face: face.screen_id().into(),
            id: id.to_string(),
        };
    }

    pub fn place_screen_block(&mut self, face: DeskFace, id: &str, at: &ScreenInsertion) -> bool {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to change its layout.".into();
            return false;
        }
        if !self.screen_block_can_move(face, id, &at.zone) {
            return false;
        }
        let Some(book_id) = self.book.clone() else {
            return false;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return false;
        };
        let add = book
            .component_catalog
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| ScreenBlock {
                id: entry.id.clone(),
                title: entry.title.clone(),
            });
        let zones = book.screens.zones_mut(face);
        let Some(dest) = zones.iter().position(|zone| zone.id == at.zone) else {
            return false;
        };
        let from = zones.iter().enumerate().find_map(|(zone, item)| {
            item.blocks
                .iter()
                .position(|block| block.id == id)
                .map(|index| (zone, index))
        });
        if at.index > zones[dest].blocks.len() || (from.is_none() && add.is_none()) {
            return false;
        }
        let insertion = at.index
            - usize::from(from.is_some_and(|(zone, index)| zone == dest && index < at.index));
        if from == Some((dest, insertion)) {
            return false;
        }
        let history = self.designer.undo.entry(book_id).or_default();
        if history.len() == 32 {
            history.remove(0);
        }
        history.push((face, zones.clone()));
        let block = match from {
            Some((zone, index)) => zones[zone].blocks.remove(index),
            None => add.expect("catalog entry checked before editing"),
        };
        zones[dest].blocks.insert(insertion, block);
        self.select_screen_block(face, id);
        if at.zone != "off" {
            self.select_screen_tab(&at.zone);
        }
        self.dirty = true;
        self.status = "Layout draft. Save to use this arrangement on the table.".into();
        true
    }

    pub fn screen_block_can_move(&self, face: DeskFace, id: &str, zone: &str) -> bool {
        let Some(book) = self.open_book_doc() else {
            return false;
        };
        if let Some(component) = book.component_catalog.iter().find(|entry| entry.id == id) {
            return component
                .faces
                .get(face.screen_id())
                .is_some_and(|placement| placement.zones.iter().any(|allowed| allowed == zone));
        }
        // Old projections lack a catalog. Preserve the legacy Hands/Journal migration.
        !(face == DeskFace::Player && zone == "play" && matches!(id, "hands" | "journal"))
    }

    pub fn undo_screen_layout(&mut self) {
        let Some(book_id) = self.book.as_ref() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| &book.id == book_id) else {
            return;
        };
        let Some((face, previous)) = self.designer.undo.get_mut(book_id).and_then(Vec::pop) else {
            return;
        };
        *book.screens.zones_mut(face) = previous;
        self.select_screen_face(face);
        self.selection = Selection::None;
        self.dirty = true;
        self.status = "Layout edit undone. Save to publish the current arrangement.".into();
    }

    pub fn select_entry(&mut self, id: &str) {
        self.editor_menu.clear();
        let Some(book) = self.book.clone() else {
            return;
        };
        self.selection = Selection::Entry {
            book,
            chapter: self.chapter.clone(),
            id: id.to_string(),
        };
        self.load_fields();
    }

    pub fn add_place(&mut self) {
        if self.refuse_locked_scenario() {
            return;
        }
        let id = {
            let Some(scene) = self.open_scenario_mut() else {
                return;
            };
            let id = fresh_id(
                &scene
                    .places
                    .iter()
                    .map(|p| p.id.clone())
                    .collect::<Vec<_>>(),
                "place",
            );
            scene.places.push(Place {
                id: id.clone(),
                name: "New place".into(),
                ..Default::default()
            });
            id
        };
        let at = self.drop_point();
        self.node_pos
            .insert(self.pos_key(&format!("place:{id}")), at);
        self.section = Section::Locations;
        self.focus.clear();
        self.select_place(&id);
    }

    pub fn add_person(&mut self) {
        if self.refuse_locked_scenario() {
            return;
        }
        let id = {
            let Some(scene) = self.open_scenario_mut() else {
                return;
            };
            let id = fresh_id(
                &scene
                    .people
                    .iter()
                    .map(|p| p.id.clone())
                    .collect::<Vec<_>>(),
                "person",
            );
            scene.people.push(Person {
                id: id.clone(),
                name: "New person".into(),
                lines: crate::model::NPC_LINES
                    .iter()
                    .map(|key| ((*key).to_string(), String::new()))
                    .collect(),
                ..Default::default()
            });
            id
        };
        self.select_person(&id);
    }

    pub fn add_item(&mut self) {
        if self.refuse_locked_scenario() {
            return;
        }
        let id = {
            let Some(scene) = self.open_scenario_mut() else {
                return;
            };
            let id = fresh_id(
                &scene.items.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
                "item",
            );
            scene.items.push(Item {
                id: id.clone(),
                name: "New item".into(),
                kind: "clue".into(),
                ..Default::default()
            });
            id
        };
        self.section = Section::Items;
        self.select_item(&id);
    }

    pub fn add_weapon(&mut self) {
        if self.refuse_locked_scenario() {
            return;
        }
        let id = {
            let Some(scene) = self.open_scenario_mut() else {
                return;
            };
            let id = fresh_id(
                &scene.items.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
                "weapon",
            );
            scene.items.push(Item {
                id: id.clone(),
                name: "New weapon".into(),
                kind: "weapon".into(),
                ..Default::default()
            });
            id
        };
        self.section = Section::Weapons;
        self.select_item(&id);
    }

    pub fn add_threat(&mut self) {
        if self.refuse_locked_scenario() {
            return;
        }
        let id = {
            let Some(scene) = self.open_scenario_mut() else {
                return;
            };
            let id = fresh_id(
                &scene
                    .threats
                    .iter()
                    .map(|threat| threat.id.clone())
                    .collect::<Vec<_>>(),
                "threat",
            );
            scene.threats.push(Threat {
                id: id.clone(),
                name: "New threat".into(),
                ..Default::default()
            });
            id
        };
        self.section = Section::People;
        self.select_threat(&id);
    }

    pub fn add_sheet(&mut self) {
        if self.refuse_locked_scenario() {
            return;
        }
        let id = {
            let Some(scene) = self.open_scenario_mut() else {
                return;
            };
            let id = fresh_id(
                &scene
                    .sheets
                    .iter()
                    .map(|sheet| sheet.id.clone())
                    .collect::<Vec<_>>(),
                "sheet",
            );
            scene.sheets.push(Sheet {
                id: id.clone(),
                name: "New character".into(),
                ..Default::default()
            });
            id
        };
        self.select_sheet(&id);
    }

    pub fn add_fact(&mut self) {
        if self.refuse_locked_scenario() {
            return;
        }
        let id = {
            let Some(scene) = self.open_scenario_mut() else {
                return;
            };
            let id = fresh_id(
                &scene.facts.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
                "fact",
            );
            scene.facts.push(Fact {
                id: id.clone(),
                ..Default::default()
            });
            id
        };
        self.select_fact(&id);
    }

    pub fn add_aim(&mut self) {
        if self.refuse_locked_scenario() {
            return;
        }
        let index = {
            let Some(scene) = self.open_scenario_mut() else {
                return;
            };
            scene.aims.push(Aim {
                name: "New aim".into(),
                when: "start".into(),
                ..Default::default()
            });
            scene.aims.len() - 1
        };
        self.select_aim(index);
    }

    pub fn edit_entity_order(&mut self, step: Option<isize>) {
        if self.refuse_locked_scenario() {
            return;
        }
        fn edit<T>(rows: &mut Vec<T>, index: Option<usize>, step: Option<isize>) -> Option<usize> {
            let index = index.filter(|&index| index < rows.len())?;
            if let Some(step) = step {
                let next = index
                    .checked_add_signed(step)
                    .filter(|&next| next < rows.len())?;
                rows.swap(index, next);
                Some(next)
            } else {
                rows.remove(index);
                Some(index)
            }
        }
        let selection = self.selection.clone();
        let Some(scene) = self.open_scenario_mut() else {
            return;
        };
        if step.is_none() {
            let protected = match &selection {
                Selection::Place(id) => scene.starting == *id || scene.places.len() <= 1,
                Selection::Sheet(_) => scene.sheets.len() <= 1,
                _ => false,
            };
            if protected {
                self.status = "Choose another starting place or keep at least one character before removing this row.".into();
                return;
            }
        }
        macro_rules! edit_id {
            ($rows:expr, $id:expr) => {{
                let index = $rows.iter().position(|row| row.id == *$id);
                edit(&mut $rows, index, step)
            }};
        }
        let moved_to = match &selection {
            Selection::Place(id) => edit_id!(scene.places, id),
            Selection::Feature { place, id } => scene
                .places
                .iter_mut()
                .find(|row| row.id == *place)
                .and_then(|loc| edit_id!(loc.features, id)),
            Selection::Person(id) => edit_id!(scene.people, id),
            Selection::Item(id) => edit_id!(scene.items, id),
            Selection::Threat(id) => edit_id!(scene.threats, id),
            Selection::Sheet(id) => edit_id!(scene.sheets, id),
            Selection::Fact(id) => edit_id!(scene.facts, id),
            Selection::Aim(index) => edit(&mut scene.aims, Some(*index), step),
            _ => None,
        };
        let Some(index) = moved_to else {
            self.status = "There is no row in that direction.".into();
            return;
        };
        if step.is_none() {
            if matches!(&selection, Selection::Place(id) if *id == self.focus) {
                self.focus.clear();
            }
            self.selection = Selection::None;
            self.status = "Removed from the draft. Check references before saving.".into();
        } else {
            if matches!(selection, Selection::Aim(_)) {
                self.selection = Selection::Aim(index);
            }
            self.status = "Order changed in the draft.".into();
        }
        self.load_fields();
    }

    pub fn connect(&mut self, from: &str, to: &str) {
        if from == to {
            return;
        }
        if let Some(scene) = self.open_scenario_mut() {
            if let Some(place) = scene.places.iter_mut().find(|p| p.id == from) {
                if !place.exits.iter().any(|exit| exit == to) {
                    place.exits.push(to.to_string());
                }
                if !place.doors.iter().any(|door| door.to == to) {
                    place.doors.push(Door {
                        to: to.to_string(),
                        ..Default::default()
                    });
                }
            }
        }
        self.dirty = true;
        self.load_fields();
    }

    pub fn disconnect(&mut self, from: &str, to: &str) {
        if let Some(scene) = self.open_scenario_mut() {
            if let Some(place) = scene.places.iter_mut().find(|p| p.id == from) {
                place.exits.retain(|exit| exit != to);
                place.doors.retain(|door| door.to != to);
            }
        }
        if self
            .graph_edge
            .as_ref()
            .is_some_and(|(a, b)| a == from && b == to)
        {
            self.graph_edge = None;
        }
        self.dirty = true;
        self.load_fields();
    }

    pub fn write_name(&mut self) {
        let text = self.name_edit.text.clone();
        let selection = self.selection.clone();
        self.write_field(selection, true, text);
    }

    pub fn write_body(&mut self) {
        let text = self.body_edit.text.clone();
        let selection = self.selection.clone();
        self.write_field(selection, false, text);
    }

    pub fn check(&mut self) {
        if self.surface == Surface::Rules {
            if self.engine && self.book.is_some() {
                if let Some(draft) = self.engine_draft() {
                    let result = draft
                        .spec()
                        .and_then(|spec| crate::catalog::check_kernel(&spec));
                    self.engine_edit().note = match result {
                        Ok(_) => "Engine draft is valid. Save to publish the settings.".into(),
                        Err(error) => error,
                    };
                }
                return;
            }
            if let Some(book) = self.open_book_doc() {
                self.status = match self.rules_with_drafts(book) {
                    Ok(_) => {
                        "Draft field types look valid. Save to apply the shared profile.".into()
                    }
                    Err(error) => error,
                };
                return;
            }
        }
        if self.surface == Surface::Board
            && self.open_scenario().is_some_and(|s| !s.file.is_empty())
        {
            self.apply_board(true);
            return;
        }
        self.status = self.check_report();
    }

    pub fn save(&mut self) {
        if self.surface == Surface::Rules {
            if !self.book_editable() {
                self.status = "Catalog ruleset — make a copy to edit.".into();
                return;
            }
            // Engine workspace can hold a declarative draft and/or profile values.
            let engine_draft_dirty = self.engine
                && self.engine_draft().is_some_and(|draft| draft.dirty())
                && self.open_book_doc().is_some_and(|book| !book.built_in);
            if engine_draft_dirty {
                self.save_engine();
                if !self.dirty {
                    return;
                }
            }
            if self.open_book_doc().is_none() {
                self.status = "Choose a ruleset to save.".into();
                return;
            }
            if let Err(error) = crate::chargen::fold_into_book(self) {
                self.status = format!("Not written. {error}");
                return;
            }
            if cfg!(test) {
                self.status = "Not written. Use an isolated rules profile to test saving.".into();
                return;
            }
            let Some(book) = self.open_book_doc() else {
                self.status = "Choose a ruleset to save.".into();
                return;
            };
            let book = match self.rules_with_drafts(book) {
                Ok(book) => book,
                Err(error) => {
                    self.status = error;
                    return;
                }
            };
            match crate::catalog::save_rules(&book, self.catalog_owner()) {
                Ok(saved) => {
                    if let Some(book) = self.books.iter_mut().find(|book| book.id == saved.id) {
                        *book = saved;
                        self.designer.undo.remove(&book.id);
                    }
                    self.dirty = false;
                    self.pending_delete = None;
                    self.load_fields();
                    self.seed_rules_rail();
                    let revision = self
                        .open_book_doc()
                        .map_or("", |book| book.revision.get(..8).unwrap_or(&book.revision));
                    self.status = format!("Rules profile saved ({revision}).");
                    self.show_flash("Rules profile saved.");
                }
                Err(error) => self.status = format!("Not written. {error}"),
            }
            return;
        }
        if self.surface == Surface::Board && !cfg!(test) {
            if !self.scenario_editable() {
                self.status = "Catalog scenario — make a copy to edit.".into();
                return;
            }
            self.apply_board(false);
        } else {
            self.status = "Not written. Use an isolated scenario to test saving.".into();
        }
    }

    pub fn reset_rules_profile(&mut self) {
        let Some(book) = self.open_book_doc().filter(|book| book.built_in).cloned() else {
            return;
        };
        let confirmation = format!("reset-rules:{}", book.id);
        if self.pending_delete.as_deref() != Some(&confirmation) {
            self.pending_delete = Some(confirmation);
            self.status =
                "Restore the built-in profile? This removes the saved override and this draft."
                    .into();
            return;
        }
        self.pending_delete = None;
        if cfg!(test) {
            return;
        }
        match crate::catalog::reset_rules(&book) {
            Ok(restored) => {
                if let Some(book) = self.books.iter_mut().find(|book| book.id == restored.id) {
                    *book = restored;
                }
                self.dirty = false;
                self.selection = Selection::None;
                self.load_fields();
                self.seed_rules_rail();
                self.designer.undo.remove(&book.id);
                self.engine_drafts.remove(&book.id);
                self.status = "Built-in Rules defaults restored.".into();
            }
            Err(error) => self.status = format!("Not reset. {error}"),
        }
    }

    fn apply_board(&mut self, dry: bool) {
        let Some(scene) = self.open_scenario() else {
            self.status = "Choose a scenario.".into();
            return;
        };
        if !dry && !self.scenario_editable() {
            self.status = "Catalog scenario — make a copy to edit.".into();
            return;
        }
        let as_owner = self.catalog_owner();
        let path = crate::hold::scenarios_dir().join(&scene.file);
        let prefix = if dry { "Check" } else { "Not written." };
        let reply = match crate::catalog::apply_board(scene, dry, as_owner) {
            Ok(reply) => reply,
            Err(error) => {
                self.status = format!("{prefix} {error}");
                return;
            }
        };
        let messages = |key| {
            reply
                .get(key)
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_str)
                .collect::<Vec<_>>()
                .join(" · ")
        };
        if reply.get("ok").and_then(serde_json::Value::as_bool) != Some(true) {
            self.status = format!("{prefix} {}", messages("issues"));
            return;
        }
        let warnings = messages("warnings");
        if dry {
            self.status = self.check_report();
        } else {
            if let Some(reloaded) = crate::catalog::read_scenario(&path) {
                if let Some(scene) = self.open_scenario_mut() {
                    *scene = reloaded;
                }
                self.load_fields();
            }
            self.dirty = false;
            self.status = if let Some(revision) =
                reply.get("revision").and_then(serde_json::Value::as_str)
            {
                let revision = revision.get(..8).unwrap_or(revision);
                let live = self
                    .desk
                    .as_ref()
                    .filter(|desk| Some(&desk.scenario_id) == self.scenario.as_ref())
                    .and(self.table_state.as_ref())
                    .and_then(|state| state.get("scenario_revision"))
                    .and_then(serde_json::Value::as_str)
                    .map(|live| format!(" Live scenario: {}.", live.get(..8).unwrap_or(live)))
                    .unwrap_or_default();
                format!(
                    "Saved revision {revision}.{live} Start a new campaign to rebuild from the saved scenario."
                )
            } else {
                "Scenario is already up to date.".into()
            };
        }
        if !warnings.is_empty() {
            // Full warning list lives in status for the inspector; the toolbar summarizes it.
            self.status.push_str("\n\nWarnings:\n");
            for warning in warnings.split(" · ").filter(|part| !part.is_empty()) {
                self.status.push_str("• ");
                self.status.push_str(warning.trim());
                self.status.push('\n');
            }
        }
    }

    pub fn write_ruleset(&mut self) {
        let name = self.draft_name.text.trim().to_string();
        let id = slug(&name);
        if id.is_empty() {
            self.status = "Name the ruleset to write it down.".into();
            return;
        }
        if self.books.iter().any(|b| b.id == id) {
            self.status = format!("{name} is already on the shelf.");
            return;
        }
        let family = self.draft_family.clone();
        let Some(template) = self.families.iter().find(|row| row.id == family) else {
            self.status = "Choose a family for this ruleset.".into();
            return;
        };
        let says = template.says.clone();
        let chapters = template.chapters.clone();
        if !self.keep_rules_draft() {
            return;
        }
        self.engine_drafts.remove(&id);
        self.books.push(Book {
            id: id.clone(),
            name,
            family,
            says,
            art: String::new(),
            credit: Credits::owned_by(&self.account.name),
            runs: false,
            chapters,
            screens: Screens::default(),
            component_catalog: Vec::new(),
            revision: String::new(),
            flags: Default::default(),
            built_in: false,
            mechanics: Default::default(),
            wait_lines: Default::default(),
            ruling_custom: false,
            ruling_sections: Vec::new(),
            kernels: None,
            runtime_status: "book_only".into(),
            kit: RulesKit::default(),
            world: serde_json::json!({}),
            characters: Vec::new(),
            forked_from: String::new(),
            character_library: serde_json::Value::Null,
            character: serde_json::Value::Null,
            procedures_origin: String::new(),
            procedures_revision: String::new(),
            procedures_intent: String::new(),
            advice: Vec::new(),
        });
        self.draft_name = TextEdit::new("");
        self.open_rules_book(&id);
        // A new ruleset starts at the part that decides the rest: how it rolls.
        self.show_design(DesignTool::Engine);
        self.dirty = true;
        self.status =
            "Unsaved ruleset. It does not roll yet: add rules and compilation writes the plan."
                .into();
    }

    /// Open a catalog Wave 3 overlay as a blank book the author can edit.
    ///
    /// The shipped catalog ruleset stays read-only. This book starts from the
    /// same procedure document a new catalog campaign pins.
    pub fn open_wave3_overlay(&mut self, family: &str) {
        let document = match enedi_core::wave3::document(family) {
            Ok(document) => document,
            Err(error) => {
                self.status = error;
                return;
            }
        };
        let label = if self.draft_name.text.trim().is_empty() {
            format!("{family} overlay")
        } else {
            self.draft_name.text.trim().to_string()
        };
        self.draft_name = TextEdit::new(&label);
        self.draft_family = "blank".into();
        self.write_ruleset();
        if self.open_book_doc().is_none() {
            return;
        }
        let values = document
            .get("values")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default();
        self.set_mechanic("procedures", document);
        for row in values {
            let Some(id) = row.get("id").and_then(serde_json::Value::as_str) else {
                continue;
            };
            if id.is_empty() || id == "procedures" {
                continue;
            }
            if row.get("type").and_then(serde_json::Value::as_str) == Some("number")
                || row
                    .get("initial")
                    .and_then(serde_json::Value::as_i64)
                    .is_some()
            {
                if let Some(initial) = row.get("initial").cloned() {
                    self.set_mechanic(id, initial);
                }
            }
        }
        self.show_design(DesignTool::Engine);
        self.status = format!("Editing the {family} overlay as a blank book.");
    }

    /// Who may edit a catalog ruleset or scenario in place.
    ///
    /// A platform admin may. So may the person running Studio from this checkout:
    /// they are the builder of the catalog. A packaged app still requires the
    /// admin role. Tests stay guests unless they sign in, so the copy path stays covered.
    pub fn catalog_owner(&self) -> bool {
        if self.platform.admin
            || self
                .platform
                .session
                .as_ref()
                .is_some_and(|session| session.is_admin_role())
        {
            return true;
        }
        !cfg!(test) && !crate::hold::is_packaged()
    }

    pub fn book_editable(&self) -> bool {
        self.open_book_doc()
            .is_some_and(|book| !book.built_in || self.catalog_owner())
    }

    /// A blank ruleset the author can change. Built-in books stay on their own compiler.
    pub fn blank_authoring(&self) -> bool {
        self.open_book_doc()
            .is_some_and(|book| book.family == "blank" && !book.built_in)
    }

    /// Book and Engine share the entry id. Runs is whether that id is a procedure.
    pub fn open_entry_in_engine(&mut self, id: &str) {
        let runs = self
            .mechanic("procedures")
            .and_then(|doc| {
                doc.get("procedures")
                    .and_then(|value| value.as_array())
                    .cloned()
            })
            .is_some_and(|rows| {
                rows.iter()
                    .any(|row| row.get("id").and_then(|value| value.as_str()) == Some(id))
            });
        self.show_engine_procedures();
        if runs {
            crate::procedure_ui::open_procedure(self, id);
            self.status = format!("{id} is open in Engine.");
        } else {
            self.status = format!("{id} has no procedure yet.");
        }
    }

    /// The next save's instruction for the procedure document.
    pub fn set_procedures_intent(&mut self, intent: &str) {
        if !self.book_editable() || !matches!(intent, "keep" | "replace" | "clear") {
            return;
        }
        let Some(id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == id) else {
            return;
        };
        book.procedures_intent = intent.into();
        self.dirty = true;
        self.status = match intent {
            "replace" => "Save will store this procedure document.".into(),
            "clear" => "Save will remove the stored procedure document. A copy is kept.".into(),
            _ => "Save will keep the stored procedure document.".into(),
        };
    }

    pub fn scenario_editable(&self) -> bool {
        self.open_scenario()
            .is_some_and(|scene| !scene.built_in || self.catalog_owner())
    }

    fn refuse_locked_scenario(&mut self) -> bool {
        if self.scenario_editable() {
            return false;
        }
        if self.open_scenario().is_some() {
            self.status = "Catalog scenario — make a copy to edit.".into();
            return true;
        }
        false
    }

    pub fn set_book_credit_field(&mut self, role: &str, value: String) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let trimmed = value.trim().chars().take(80).collect::<String>();
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        let slot = match role {
            "designer" => &mut book.credit.designer,
            "author" => &mut book.credit.author,
            "publisher" => &mut book.credit.publisher,
            "developer" => &mut book.credit.developer,
            _ => return,
        };
        if *slot == trimmed {
            return;
        }
        *slot = trimmed;
        self.dirty = true;
    }

    pub fn set_scenario_credit_field(&mut self, role: &str, value: String) {
        if !self.scenario_editable() {
            self.status = "Catalog scenario — make a copy to edit.".into();
            return;
        }
        let trimmed = value.trim().chars().take(80).collect::<String>();
        let Some(scene) = self.open_scenario_mut() else {
            return;
        };
        let slot = match role {
            "designer" => &mut scene.credit.designer,
            "author" => &mut scene.credit.author,
            "publisher" => &mut scene.credit.publisher,
            "developer" => &mut scene.credit.developer,
            _ => return,
        };
        if *slot == trimmed {
            return;
        }
        *slot = trimmed;
        self.dirty = true;
    }

    /// Fork a catalog ruleset into an editable copy; retains original designer/publisher.
    pub fn duplicate_ruleset(&mut self, id: &str) {
        if !self.keep_rules_draft() {
            return;
        }
        let Some(source) = self.books.iter().find(|book| book.id == id).cloned() else {
            self.status = "Ruleset not found.".into();
            return;
        };
        let base_name = format!("{} copy", source.name);
        let mut stem = slug(&base_name);
        if stem.is_empty() {
            stem = format!("{}-copy", source.id);
        }
        let mut n = 2;
        let mut new_id = stem.clone();
        while self.books.iter().any(|book| book.id == new_id) {
            new_id = format!("{stem}-{n}");
            n += 1;
        }
        let name = if n == 2 {
            base_name
        } else {
            format!("{} copy ({})", source.name, n - 1)
        };
        let mut book = source;
        if book.forked_from.is_empty() {
            book.forked_from = book.id.clone();
        }
        book.id = new_id.clone();
        book.name = name;
        book.built_in = false;
        book.revision.clear();
        book.credit = Credits::from_fork(&book.credit, &self.account.name);
        crate::chargen::fork_cast(&mut book);
        self.engine_drafts.remove(&new_id);
        self.books.push(book);
        self.open_rules_book(&new_id);
        self.rules_mine = true;
        self.dirty = true;
        self.status = "Editable copy created. Save to keep it.".into();
        self.show_flash("Editable copy created.");
    }

    /// A blank scenario for the open ruleset. The shelf falls back to a catalog ruleset.
    pub fn new_scenario(&mut self) {
        let mut n = 1;
        let (id, title) = loop {
            let title = if n == 1 {
                "Untitled scenario".to_string()
            } else {
                format!("Untitled scenario {n}")
            };
            let id = slug(&title);
            if !self
                .scenarios
                .iter()
                .any(|scene| scene.id == id || scene.file == format!("{id}.yaml"))
            {
                break (id, title);
            }
            n += 1;
        };
        let ruleset = self
            .book
            .clone()
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| {
                if self.books.iter().any(|book| book.id == "dicebound") {
                    "dicebound".into()
                } else {
                    "ember-lite".into()
                }
            });
        if cfg!(test) {
            self.status = "Not written. Use an isolated scenario folder to test creating.".into();
            return;
        }
        match crate::catalog::create_scenario(&id, &title, &ruleset) {
            Ok(mut scene) => {
                scene.built_in = false;
                if scene.credit.author.is_empty() && !self.account.name.trim().is_empty() {
                    scene.credit.author = self.account.name.trim().to_string();
                }
                let new_id = scene.id.clone();
                self.scenarios.push(scene);
                self.archived_view = false;
                self.open_scenario_board(&new_id);
                self.status = format!("{title} created. Name it in the inspector, then Save.");
                self.show_flash("New scenario created.");
            }
            Err(error) => self.status = format!("Could not create a scenario. {error}"),
        }
    }

    /// Fork a catalog scenario into an editable copy; retains original designer/publisher.
    pub fn duplicate_scenario(&mut self, id: &str) {
        let Some(source) = self.scenarios.iter().find(|scene| scene.id == id).cloned() else {
            self.status = "Scenario not found.".into();
            return;
        };
        let base_title = format!("{} copy", source.title);
        let mut stem = slug(&base_title);
        if stem.is_empty() {
            stem = format!("{}-copy", source.id);
        }
        let mut n = 2;
        let mut new_id = stem.clone();
        while self.scenarios.iter().any(|scene| scene.id == new_id) {
            new_id = format!("{stem}-{n}");
            n += 1;
        }
        let title = if n == 2 {
            base_title
        } else {
            format!("{} copy ({})", source.title, n - 1)
        };
        if cfg!(test) {
            let mut scene = source;
            scene.id = new_id.clone();
            scene.title = title;
            scene.file = format!("{new_id}.yaml");
            scene.built_in = false;
            scene.credit = Credits::from_fork(&scene.credit, &self.account.name);
            self.scenarios.push(scene);
            self.open_scenario_board(&new_id);
            self.dirty = true;
            self.status = "Editable copy created.".into();
            return;
        }
        let created = match crate::catalog::create_scenario(&new_id, &title, &source.ruleset) {
            Ok(scene) => scene,
            Err(error) => {
                self.status = format!("Could not copy. {error}");
                return;
            }
        };
        let file = created.file.clone();
        let source_yaml = created.source_yaml.clone();
        let mut scene = source;
        scene.id = created.id;
        scene.title = title;
        scene.file = file;
        scene.source_yaml = source_yaml;
        scene.built_in = false;
        scene.credit = Credits::from_fork(&scene.credit, &self.account.name);
        match crate::catalog::apply_board(&scene, false, false) {
            Ok(reply) if reply.get("ok").and_then(|v| v.as_bool()) == Some(true) => {
                let path = crate::hold::scenarios_dir().join(&scene.file);
                if let Some(reloaded) = crate::catalog::read_scenario(&path) {
                    if let Some(existing) =
                        self.scenarios.iter_mut().find(|row| row.id == reloaded.id)
                    {
                        *existing = reloaded.clone();
                    } else {
                        self.scenarios.push(reloaded);
                    }
                } else if let Some(existing) =
                    self.scenarios.iter_mut().find(|row| row.id == scene.id)
                {
                    *existing = scene.clone();
                } else {
                    self.scenarios.push(scene.clone());
                }
                self.open_scenario_board(&new_id);
                self.dirty = false;
                self.status = "Editable copy created.".into();
                self.show_flash("Editable copy created.");
            }
            Ok(reply) => {
                let issues = reply
                    .get("issues")
                    .and_then(|v| v.as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v.as_str())
                    .collect::<Vec<_>>()
                    .join(" · ");
                self.status = format!("Could not copy. {issues}");
            }
            Err(error) => self.status = format!("Could not copy. {error}"),
        }
    }

    pub fn check_report(&self) -> String {
        let Some(scene) = self.open_scenario() else {
            return "Pick a scenario to check.".into();
        };
        let mut problems = Vec::new();
        if scene.places.iter().all(|p| p.id != scene.starting) {
            problems.push(format!(
                "the starting place {} is not on the board",
                scene.starting
            ));
        }
        for place in &scene.places {
            if place.name.trim().is_empty() {
                problems.push(format!("{} has no name", place.id));
            }
            for exit in &place.exits {
                if scene.places.iter().all(|other| &other.id != exit) {
                    problems.push(format!(
                        "{} lists a door to {exit}, which is not a place",
                        place.name
                    ));
                }
            }
        }
        for person in &scene.people {
            if person.name.trim().is_empty() {
                problems.push(format!("{} has no name", person.id));
            }
        }
        for item in &scene.items {
            if item.name.trim().is_empty() {
                problems.push(format!("{} has no name", item.id));
            }
        }
        if problems.is_empty() {
            let start = scene
                .places
                .iter()
                .find(|p| p.id == scene.starting)
                .map(|p| p.name.as_str())
                .unwrap_or(scene.starting.as_str());
            format!(
                "{}: {} places. Starting place is {start}. Names and doors line up.",
                scene.title,
                scene.places.len()
            )
        } else {
            format!("{}: {}.", scene.title, problems.join("; "))
        }
    }

    pub fn open_scenario(&self) -> Option<&Scenario> {
        let id = self.scenario.as_deref()?;
        self.scenarios.iter().find(|s| s.id == id)
    }

    pub fn open_book_doc(&self) -> Option<&Book> {
        let id = self.book.as_deref()?;
        self.books.iter().find(|b| b.id == id)
    }

    pub fn current_chapter(&self) -> Option<&Chapter> {
        self.open_book_doc()?
            .chapters
            .iter()
            .find(|c| c.id == self.chapter)
    }

    fn open_scenario_mut(&mut self) -> Option<&mut Scenario> {
        let id = self.scenario.clone()?;
        self.scenarios.iter_mut().find(|s| s.id == id)
    }

    fn select_first_in_section(&mut self) {
        let choice = self.open_scenario().map(|scene| match self.section {
            Section::Locations => scene.places.first().map(|p| Selection::Place(p.id.clone())),
            Section::People => scene
                .people
                .first()
                .map(|p| Selection::Person(p.id.clone())),
            Section::Items => scene
                .items
                .iter()
                .find(|item| !item.is_gear())
                .map(|item| Selection::Item(item.id.clone())),
            Section::Weapons => scene
                .items
                .iter()
                .find(|item| item.is_gear())
                .map(|item| Selection::Item(item.id.clone())),
            Section::Flow => scene
                .facts
                .first()
                .map(|fact| Selection::Fact(fact.id.clone()))
                .or_else(|| scene.aims.first().map(|_| Selection::Aim(0))),
            Section::Sheets => scene
                .sheets
                .first()
                .map(|sheet| Selection::Sheet(sheet.id.clone())),
            Section::Stats => Some(Selection::StatsOverview),
        });
        self.selection = choice.flatten().unwrap_or(Selection::None);
        if self.section == Section::Stats {
            crate::stats::refresh_dashboard(self);
        }
        self.load_fields();
    }

    fn seed_credit_drafts(&mut self, prefix: &str, credit: &Credits) {
        for (role, value) in [
            ("designer", credit.designer.as_str()),
            ("author", credit.author.as_str()),
            ("publisher", credit.publisher.as_str()),
            ("developer", credit.developer.as_str()),
        ] {
            let key = format!("{prefix}-credit-{role}");
            self.drafts
                .entry(key)
                .and_modify(|edit| edit.text = value.to_string())
                .or_insert_with(|| TextEdit::new(value));
        }
    }

    pub(crate) fn load_fields(&mut self) {
        let (name, body) = self.fields_of();
        self.name_edit = TextEdit::new(name);
        self.body_edit = TextEdit::new(body);
        self.rule_size_edit = NumberFieldState::new(
            self.selected_rule_entry()
                .filter(|entry| matches!(entry.kind.as_str(), "track" | "clock"))
                .map(|entry| entry.details.size as f64),
        );
        let kit_face = self.drafts.get("@kit.face").map(|edit| edit.text.clone());
        let session: Vec<(String, String)> = self
            .drafts
            .iter()
            .filter(|(key, _)| key.starts_with('@'))
            .map(|(key, edit)| (key.clone(), edit.text.clone()))
            .collect();
        let pairs = self.draft_pairs();
        self.drafts.clear();
        for (key, value) in pairs {
            self.drafts.insert(key, TextEdit::new(value));
        }
        if let Some(credit) = self.open_scenario().map(|scene| scene.credit.clone()) {
            self.seed_credit_drafts("scenario", &credit);
        }
        if let Some(credit) = self.open_book_doc().map(|book| book.credit.clone()) {
            self.seed_credit_drafts("book", &credit);
        }
        if let Selection::KitEntry { kind, .. } = &self.selection {
            let editor = self
                .open_book_doc()
                .map(|book| book.kit.kind_editor(kind))
                .unwrap_or_else(|| kind.clone());
            match editor.as_str() {
                "puzzles" => self.seed_kit_puzzle_element_drafts(),
                "items" => {
                    self.seed_kit_ability_drafts();
                    self.seed_kit_effect_drafts();
                }
                "enemies" => self.seed_kit_enemy_drafts(),
                "tokens" => self.seed_kit_play_drafts(),
                _ => {}
            }
        }
        if self.kit {
            self.seed_kit_kind_spec_drafts();
        }
        if matches!(self.selection, Selection::Threat(_)) {
            self.seed_all_enemy_clock_drafts();
        }
        if let Some(face) = kit_face {
            self.draft_mut("@kit.face").text = face;
        }
        for (key, value) in session {
            self.drafts.insert(key, TextEdit::new(value));
        }
        self.seed_card_name_drafts();
    }

    fn seed_card_name_drafts(&mut self) {
        let cards = self
            .mechanic("procedures")
            .and_then(|doc| doc.get("cards").and_then(|rows| rows.as_array()).cloned())
            .unwrap_or_default();
        for card in cards {
            let Some(id) = card.get("id").and_then(|value| value.as_str()) else {
                continue;
            };
            if id.is_empty() {
                continue;
            }
            let label = card
                .get("label")
                .and_then(|value| value.as_str())
                .filter(|text| !text.is_empty())
                .unwrap_or(id);
            let key = format!("definition-card-{id}-name");
            self.drafts
                .entry(key)
                .or_insert_with(|| TextEdit::new(label));
        }
    }

    fn seed_all_enemy_clock_drafts(&mut self) {
        let raw = self
            .drafts
            .get("enemies")
            .map(|d| d.text.clone())
            .unwrap_or_else(|| "[]".into());
        let Ok(doc) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return;
        };
        let Some(rows) = doc.as_array() else {
            return;
        };
        for (ei, enemy) in rows.iter().enumerate() {
            let Some(clocks) = enemy.get("clocks").and_then(|v| v.as_array()) else {
                continue;
            };
            for (ci, clock) in clocks.iter().enumerate() {
                self.seed_enemy_clock_draft(ei, ci, clock);
            }
        }
    }

    pub fn seed_enemy_clock_draft(
        &mut self,
        enemy_index: usize,
        clock_index: usize,
        clock: &serde_json::Value,
    ) {
        let prefix = format!("@enemy.{enemy_index}.clock.{clock_index}");
        let when = clock.get("when").cloned().unwrap_or(serde_json::json!({}));
        self.set_draft(
            &format!("{prefix}.when_kind"),
            when.get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("stat_below"),
        );
        for key in [
            "stat", "value", "who", "status", "from", "to", "role", "n", "compare", "event",
            "ability",
        ] {
            if let Some(v) = when.get(key) {
                let text = match v {
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::String(t) => t.clone(),
                    _ => String::new(),
                };
                self.set_draft(&format!("{prefix}.when_{key}"), &text);
            }
        }
        self.set_draft(
            &format!("{prefix}.shape"),
            clock
                .get("shape")
                .and_then(|v| v.as_str())
                .unwrap_or("schedule"),
        );
        let beat = clock
            .get("on_fill")
            .cloned()
            .or_else(|| {
                clock
                    .get("beats")
                    .and_then(|v| v.as_array())
                    .and_then(|a| a.first().cloned())
            })
            .unwrap_or(serde_json::json!({}));
        self.set_draft(
            &format!("{prefix}.op"),
            beat.get("op")
                .or_else(|| beat.get("do"))
                .and_then(|v| v.as_str())
                .unwrap_or("climate"),
        );
        for key in [
            "climate",
            "encounter",
            "status",
            "event",
            "ability",
            "text",
            "stinger",
            "rounds",
        ] {
            let text = match beat.get(key) {
                Some(serde_json::Value::Number(n)) => n.to_string(),
                Some(serde_json::Value::String(t)) => t.clone(),
                _ => String::new(),
            };
            self.set_draft(&format!("{prefix}.{key}"), &text);
        }
    }

    /// Fold `@enemy.*.clock.*` inspector drafts into the enemies JSON draft before save.
    fn apply_enemy_clock_drafts_to_enemies(&mut self) {
        let raw = self
            .drafts
            .get("enemies")
            .map(|d| d.text.clone())
            .unwrap_or_else(|| "[]".into());
        let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&raw) else {
            return;
        };
        let enemy_count = doc.as_array().map(|rows| rows.len()).unwrap_or(0);
        let mut jobs: Vec<(usize, usize, String, Vec<String>)> = Vec::new();
        for ei in 0..enemy_count {
            let clocks_len = doc
                .get(ei)
                .and_then(|enemy| enemy.get("clocks"))
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0);
            for ci in 0..clocks_len {
                let prefix = format!("@enemy.{ei}.clock.{ci}");
                let when_kind = self
                    .drafts
                    .get(&format!("{prefix}.when_kind"))
                    .map(|d| d.text.clone())
                    .unwrap_or_default();
                if when_kind.is_empty() {
                    continue;
                }
                let params = self.world_trigger_params(&when_kind);
                jobs.push((ei, ci, when_kind, params));
            }
        }
        for (ei, ci, when_kind, params) in jobs {
            let prefix = format!("@enemy.{ei}.clock.{ci}");
            let mut values = std::collections::HashMap::<String, String>::new();
            for key in [
                "shape",
                "op",
                "climate",
                "encounter",
                "status",
                "event",
                "ability",
                "text",
                "stinger",
                "rounds",
            ] {
                if let Some(edit) = self.drafts.get(&format!("{prefix}.{key}")) {
                    values.insert(key.into(), edit.text.clone());
                }
            }
            for param in &params {
                if let Some(edit) = self.drafts.get(&format!("{prefix}.when_{param}")) {
                    values.insert(format!("when_{param}"), edit.text.clone());
                }
            }
            let Some(clock) = doc
                .pointer_mut(&format!("/{ei}/clocks/{ci}"))
                .and_then(|v| v.as_object_mut())
            else {
                continue;
            };
            let mut when = serde_json::Map::new();
            when.insert("kind".into(), serde_json::Value::String(when_kind));
            for param in params {
                let value = values
                    .get(&format!("when_{param}"))
                    .cloned()
                    .unwrap_or_default();
                if value.is_empty() {
                    continue;
                }
                if matches!(param.as_str(), "value" | "n") {
                    if let Ok(n) = value.parse::<i64>() {
                        when.insert(param, serde_json::json!(n));
                        continue;
                    }
                }
                when.insert(param, serde_json::Value::String(value));
            }
            clock.insert("when".into(), serde_json::Value::Object(when));
            let shape = values.get("shape").cloned().unwrap_or_default();
            if !shape.is_empty() {
                clock.insert("shape".into(), serde_json::Value::String(shape.clone()));
            }
            let op = values.get("op").cloned().unwrap_or_default();
            let mut beat = serde_json::Map::new();
            beat.insert("after".into(), serde_json::json!(1));
            if !op.is_empty() {
                beat.insert("op".into(), serde_json::Value::String(op));
            }
            for key in [
                "climate",
                "encounter",
                "status",
                "event",
                "ability",
                "text",
                "stinger",
            ] {
                if let Some(value) = values.get(key).filter(|v| !v.is_empty()) {
                    beat.insert(key.into(), serde_json::Value::String(value.clone()));
                }
            }
            if let Some(rounds) = values.get("rounds") {
                if let Ok(n) = rounds.parse::<i64>() {
                    beat.insert("rounds".into(), serde_json::json!(n));
                }
            }
            if shape == "progress" {
                clock.insert("on_fill".into(), serde_json::Value::Object(beat));
                clock.remove("beats");
            } else {
                clock.insert(
                    "beats".into(),
                    serde_json::json!([serde_json::Value::Object(beat)]),
                );
                clock.remove("on_fill");
            }
        }
        // Fold into the draft only. The caller is `commit_selection`; committing from here
        // would call back into this function without end.
        self.drafts
            .insert("enemies".into(), TextEdit::new(&doc.to_string()));
    }

    fn seed_kit_kind_spec_drafts(&mut self) {
        let kind = self.kit_kind.clone();
        let Some(book) = self.open_book_doc() else {
            return;
        };
        let custom = book
            .kit
            .kind_specs()
            .into_iter()
            .find(|spec| spec.id == kind && !spec.builtin);
        let Some(spec) = custom else {
            self.drafts.remove("_kind.label");
            self.drafts.remove("_kind.fields");
            return;
        };
        let fields = spec.fields.join(", ");
        self.drafts
            .insert("_kind.label".into(), TextEdit::new(&spec.label));
        self.drafts
            .insert("_kind.fields".into(), TextEdit::new(&fields));
    }

    pub fn commit_kit_kind_spec(&mut self) {
        let kind = self.kit_kind.clone();
        let label = self
            .drafts
            .get("_kind.label")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let fields_raw = self
            .drafts
            .get("_kind.fields")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let fields = parse_kind_fields_list(&fields_raw);
        let Some(book_id) = self.book.clone() else {
            return;
        };
        let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
            return;
        };
        let mut specs = book.kit.kind_specs();
        let Some(spec) = specs
            .iter_mut()
            .find(|spec| spec.id == kind && !spec.builtin)
        else {
            return;
        };
        let title = if label.trim().is_empty() {
            kind.replace('-', " ")
        } else {
            label.trim().to_string()
        };
        spec.label = title;
        spec.fields = fields;
        book.kit.kinds = specs;
        self.dirty = true;
    }

    pub fn draft_mut(&mut self, key: &str) -> &mut TextEdit {
        self.drafts
            .entry(key.to_string())
            .or_insert_with(|| TextEdit::new(""))
    }

    pub fn set_draft(&mut self, key: &str, value: &str) {
        self.drafts.insert(key.to_string(), TextEdit::new(value));
        self.commit_selection();
    }

    pub fn audio_names(&self) -> Vec<String> {
        let Some(dir) = self.audio_folder() else {
            return Vec::new();
        };
        crate::audio::list(&dir)
    }

    pub fn is_previewing(&self) -> bool {
        self.preview.is_some() || self.filter_voice.is_some()
    }

    pub fn playing_clip(&self, scenario_file: &str, name: &str) -> bool {
        self.preview_owner == scenario_file
            && self.preview_file == name
            && (self.preview.is_some() || self.filter_voice.is_some())
    }

    pub fn playhead(&self) -> f32 {
        if let Some(voice) = &self.filter_voice {
            return voice.fraction();
        }
        let Some(player) = &self.preview else {
            return 0.0;
        };
        let duration = player.duration().unwrap_or(0.0);
        if duration <= 0.0 {
            return 0.0;
        }
        (player.time() / duration).clamp(0.0, 1.0) as f32
    }

    pub fn clip_clock(&self) -> (f64, f64) {
        if let Some(voice) = &self.filter_voice {
            return (voice.time(), voice.duration());
        }
        let Some(player) = &self.preview else {
            return (0.0, 0.0);
        };
        (player.time(), player.duration().unwrap_or(0.0))
    }

    pub fn play_loop(&mut self, name: &str) {
        if name.is_empty() {
            self.stop_loop();
            return;
        }
        let owner = self
            .open_scenario()
            .map(|scene| scene.file.clone())
            .unwrap_or_default();
        if self.playing_clip(&owner, name) {
            self.stop_loop();
            return;
        }
        let Some(path) = self.audio_folder().map(|dir| dir.join(name)) else {
            self.status = "This scenario has no audio folder.".into();
            return;
        };
        if !path.is_file() {
            self.status = format!("{name} is not in this scenario's audio folder.");
            return;
        }
        self.stop_loop();
        let span = crate::audio::shown(&path);
        self.preview_path = path.clone();
        self.preview_owner = self
            .open_scenario()
            .map(|scene| scene.file.clone())
            .unwrap_or_default();
        self.preview_file = name.to_string();
        if self.start_filtered(&path, span, true) {
            self.status = format!("Playing {name}.");
            return;
        }
        let player = Player::audio(path);
        player.set_looping(span.native_loop());
        self.arm(span, &player);
        player.play();
        self.preview = Some(player);
        self.status = format!("Playing {name}.");
    }

    pub fn toggle_audio_edit(&mut self, scenario_file: &str, name: &str) {
        let key = format!("{scenario_file}-{name}");
        if self.audio_edit == key {
            self.audio_edit.clear();
        } else {
            self.audio_edit = key;
        }
    }

    pub fn play_clip(&mut self, scenario_file: &str, name: &str) {
        if self.playing_clip(scenario_file, name) {
            self.stop_loop();
            return;
        }
        self.open_clip(scenario_file, name, true);
    }

    pub fn scrub_clip(&mut self, scenario_file: &str, name: &str, fraction: f32, exact: bool) {
        if !self.playing_clip(scenario_file, name) {
            self.open_clip(scenario_file, name, false);
        }
        self.scrub_want = Some(fraction.clamp(0.0, 1.0));
        self.scrub_exact = exact;
        self.apply_scrub();
    }

    pub fn follow_preview(&mut self) {
        self.apply_scrub();
        if self.sync_filter() {
            return;
        }
        self.wrap_preview();
    }

    /// Keep a filtered preview on the staged tone. Returns when that voice owns playback.
    fn sync_filter(&mut self) -> bool {
        let path = self.preview_path.clone();
        if !path.is_file() || self.preview_file.is_empty() {
            return false;
        }
        let span = crate::audio::shown_asset(&path);
        if !span.needs_voice() {
            if let Some(voice) = self.filter_voice.take() {
                let at = voice.time();
                drop(voice);
                self.reopen_unfiltered(&path, at);
            }
            return false;
        }
        if self
            .filter_voice
            .as_ref()
            .is_some_and(|voice| voice.ended())
        {
            self.stop_loop();
            return false;
        }
        if let Some(voice) = &self.filter_voice {
            voice.retune(span, self.preview_level, self.preview_rate);
            return true;
        }
        let at = self.preview.as_ref().map(Player::time).unwrap_or(0.0);
        if let Some(player) = self.preview.take() {
            player.pause();
        }
        self.drop_overlap();
        match crate::voice::Voice::open(&path, span, self.preview_level, self.preview_rate, at) {
            Ok(voice) => {
                self.filter_voice = Some(voice);
                true
            }
            Err(err) => {
                self.status = err;
                self.reopen_unfiltered(&path, at);
                false
            }
        }
    }

    fn reopen_unfiltered(&mut self, path: &std::path::Path, at: f64) {
        let span = crate::audio::shown_asset(path);
        let player = Player::audio(path);
        player.set_looping(span.native_loop());
        player.set_rate(self.preview_rate);
        player.set_volume((span.gain * self.preview_level).clamp(0.0, 1.0));
        if at > 0.05 {
            player.seek(at);
        }
        player.play();
        self.preview = Some(player);
    }

    /// Keep preview playback inside the loop marks.
    ///
    /// A partial region cannot use the player's whole-file loop. The return is a second
    /// voice that starts at the loop mark while the first is still leaving, with an
    /// equal-power crossfade so the join does not dip. Fade out belongs to a clip that
    /// plays once. Fade in belongs to the first pass.
    fn wrap_preview(&mut self) {
        if self.scrub_want.is_some() {
            self.drop_overlap();
            return;
        }
        let Some(player) = &self.preview else {
            return;
        };
        let ended = matches!(player.state(), rune::PlayerState::Ended);
        if !player.is_playing() && !ended && self.preview_seam.is_none() {
            return;
        }
        let path = if self.preview_path.is_file() {
            self.preview_path.clone()
        } else if let Some(path) =
            crate::audio::folder(&self.preview_owner).map(|dir| dir.join(&self.preview_file))
        {
            path
        } else {
            return;
        };
        let span = crate::audio::shown_asset(&path);
        let duration = player.duration().unwrap_or(0.0);
        let time = player.time();
        if (player.rate() - self.preview_rate).abs() > 0.0005 {
            player.set_rate(self.preview_rate);
        }
        let native = span.native_loop();
        if player.looping() != native {
            player.set_looping(native);
        }
        let base = (span.gain * self.preview_level).clamp(0.0, 1.0);
        if !span.looping {
            let level = if duration > 0.0 {
                let start = f64::from(span.start) * duration;
                let end = f64::from(span.end) * duration;
                (span.once_level(time, start, end) * self.preview_level).clamp(0.0, 1.0)
            } else {
                base
            };
            self.set_heard(player, level);
            if ended {
                self.stop_loop();
            }
            return;
        }
        if native || duration <= 0.0 {
            self.set_heard(player, base);
            return;
        }
        let start = f64::from(span.start) * duration;
        let end = f64::from(span.end) * duration;
        let region = (end - start).max(0.05);
        let asked = f64::from(span.crossfade);
        let lead = if asked > 0.05 { asked } else { 0.08 }.clamp(0.04, region * 0.5);
        if self.preview_seam.is_none() && time + 0.05 < start {
            player.seek(start);
            if !player.is_playing() {
                player.play();
            }
            return;
        }
        if self.preview_seam.is_none() && time >= end - lead && time < end {
            let next = Player::audio(path.clone());
            next.set_looping(false);
            next.set_rate(self.preview_rate);
            next.set_volume(0.0);
            next.seek(start);
            next.play();
            self.preview_next = Some(next);
            self.preview_seam = Some(time);
        }
        if let Some(seam) = self.preview_seam {
            let along = ((time - seam) / lead).clamp(0.0, 1.0);
            let (out_gain, in_gain) = crate::audio::cross_gains(along);
            self.set_heard(player, base * out_gain);
            let incoming_at = self.preview_next.as_ref().map(Player::time).unwrap_or(0.0);
            if let Some(next) = &self.preview_next {
                if (next.rate() - self.preview_rate).abs() > 0.0005 {
                    next.set_rate(self.preview_rate);
                }
                self.set_heard(next, base * in_gain);
            }
            let arrived = incoming_at >= start - 0.03 && incoming_at < end;
            let faded = arrived && incoming_at + 0.03 >= start + lead;
            let overdue = time >= end + 0.2;
            if faded || (overdue && arrived) {
                if let Some(old) = self.preview.take() {
                    old.pause();
                }
                self.preview = self.preview_next.take();
                self.preview_seam = None;
                self.preview_laps = self.preview_laps.saturating_add(1);
                if let Some(next) = &self.preview {
                    self.set_heard(next, base);
                    if !next.is_playing() {
                        next.play();
                    }
                }
            } else if overdue {
                player.seek(start);
                if !player.is_playing() {
                    player.play();
                }
                self.drop_overlap();
                self.preview_laps = self.preview_laps.saturating_add(1);
            }
            return;
        }
        let body = (span.loop_body(time, start, self.preview_laps == 0) * self.preview_level)
            .clamp(0.0, 1.0);
        self.set_heard(player, body);
        if ended || time >= end {
            player.seek(start);
            if ended || !player.is_playing() {
                player.play();
            }
            self.preview_laps = self.preview_laps.saturating_add(1);
        }
    }

    fn apply_scrub(&mut self) {
        let Some(fraction) = self.scrub_want else {
            return;
        };
        if let Some(voice) = &self.filter_voice {
            voice.seek(fraction);
            if self.scrub_exact {
                self.scrub_want = None;
            }
            return;
        }
        let Some(player) = &self.preview else {
            return;
        };
        let duration = player.duration().unwrap_or(0.0);
        if duration <= 0.0 {
            return;
        }
        let to = f64::from(fraction) * duration;
        if self.scrub_exact {
            player.seek(to);
            self.scrub_want = None;
        } else {
            player.seek_fast(to);
        }
    }

    fn open_clip(&mut self, scenario_file: &str, name: &str, play: bool) {
        let Some(dir) = crate::audio::folder(scenario_file) else {
            self.status = "This scenario has no audio folder.".into();
            return;
        };
        let (path, span, take) = if name.ends_with(".playlist.json") {
            let Some(list) = crate::audio::read_playlist(&dir.join(name)) else {
                self.status = format!("{name} is not in this scenario's audio folder.");
                return;
            };
            let Some(take) = self.choose_take(&list.takes, play) else {
                self.status = "This playlist has no takes.".into();
                return;
            };
            let path = dir.join(&take);
            (path, list.span, take)
        } else {
            (
                dir.join(name),
                crate::audio::shown(&dir.join(name)),
                String::new(),
            )
        };
        if !path.is_file() {
            self.status = format!(
                "{} is not in this scenario's audio folder.",
                path.file_name()
                    .and_then(|file| file.to_str())
                    .unwrap_or(name)
            );
            return;
        }
        let heard = take.clone();
        self.stop_loop();
        self.preview_path = path.clone();
        self.preview_owner = scenario_file.to_string();
        self.preview_file = name.to_string();
        if !heard.is_empty() {
            self.last_take = heard.clone();
            self.preview_take = heard.clone();
        }
        if self.start_filtered(&path, span, play) {
            if play {
                self.status = if heard.is_empty() {
                    format!("Playing {name}.")
                } else {
                    format!("Playing {heard}.")
                };
            }
            return;
        }
        let player = Player::audio(path);
        player.set_looping(span.native_loop());
        self.arm(span, &player);
        if play {
            player.play();
            self.status = if heard.is_empty() {
                format!("Playing {name}.")
            } else {
                format!("Playing {heard}.")
            };
        }
        self.preview = Some(player);
    }

    fn start_filtered(
        &mut self,
        path: &std::path::Path,
        span: crate::audio::LoopSpan,
        play: bool,
    ) -> bool {
        if !span.needs_voice() {
            return false;
        }
        let (pitch, volume) = crate::audio::roll();
        let (rate, level) = crate::audio::vary(span, pitch, volume);
        self.preview_rate = rate;
        self.preview_level = level;
        match crate::voice::Voice::open(path, span, level, rate, 0.0) {
            Ok(voice) => {
                if !play {
                    voice.pause();
                }
                self.filter_voice = Some(voice);
                true
            }
            Err(err) => {
                self.status = err;
                false
            }
        }
    }

    fn choose_take(&self, takes: &[String], play: bool) -> Option<String> {
        if play {
            crate::audio::pick_take(takes, &self.last_take, crate::audio::roll().0)
        } else if takes.iter().any(|take| take == &self.last_take) {
            Some(self.last_take.clone())
        } else {
            takes.first().cloned()
        }
    }

    fn arm(&mut self, span: crate::audio::LoopSpan, player: &Player) {
        let (pitch, volume) = crate::audio::roll();
        let (rate, level) = crate::audio::vary(span, pitch, volume);
        self.preview_rate = rate;
        self.preview_level = level;
        player.set_rate(rate);
        player.set_volume((span.gain * level).clamp(0.0, 1.0));
    }

    pub fn playing_take(&self) -> &str {
        &self.preview_take
    }

    pub fn stop_preview_owned(&mut self, scenario_file: &str) {
        if self.preview_owner == scenario_file {
            self.stop_loop();
        }
    }

    pub fn stop_loop(&mut self) {
        if let Some(player) = &self.preview {
            player.pause();
        }
        self.preview = None;
        self.filter_voice = None;
        self.preview_owner.clear();
        self.preview_file.clear();
        self.preview_take.clear();
        self.preview_rate = 1.0;
        self.preview_level = 1.0;
        self.preview_laps = 0;
        self.drop_overlap();
        self.preview_path = std::path::PathBuf::new();
        self.scrub_want = None;
    }

    fn drop_overlap(&mut self) {
        if let Some(player) = self.preview_next.take() {
            player.pause();
        }
        self.preview_seam = None;
    }

    fn set_heard(&self, player: &Player, level: f32) {
        let level = level.clamp(0.0, 1.0);
        if (player.volume() - level).abs() > 0.0005 {
            player.set_volume(level);
        }
    }

    pub fn pick_asset(&mut self, tx: &mut rune::Tx) {
        let kind = self.asset;
        let (title, label, exts) = asset_dialog(kind);
        let options = rune::FileDialogOptions {
            title: title.into(),
            ..Default::default()
        }
        .filter(label, exts);
        if kind == AssetKind::Sfx {
            tx.open_files(options, move |s: &mut Studio, result, _| {
                if let Ok(Some(paths)) = result {
                    s.store_sfx(paths);
                }
            });
            return;
        }
        tx.open_file(options, move |s: &mut Studio, result, _| {
            if let Ok(Some(path)) = result {
                s.store_asset(kind, path);
            }
        });
    }

    pub fn pick_takes(&mut self, scenario_file: &str, card: &str, tx: &mut rune::Tx) {
        let scenario_file = scenario_file.to_string();
        let card = card.to_string();
        let options = rune::FileDialogOptions {
            title: "Add takes".into(),
            ..Default::default()
        }
        .filter("Audio", AUDIO_EXT);
        tx.open_files(options, move |s: &mut Studio, result, _| {
            if let Ok(Some(paths)) = result {
                s.attach_takes(&scenario_file, &card, paths);
            }
        });
    }

    pub fn store_sfx(&mut self, sources: Vec<std::path::PathBuf>) {
        if sources.len() <= 1 {
            if let Some(path) = sources.into_iter().next() {
                self.store_asset(AssetKind::Sfx, path);
            }
            return;
        }
        let Some(dir) = crate::audio::beside_kind(crate::assets::LIBRARY, "audio") else {
            self.status = "The library folder could not be opened.".into();
            return;
        };
        let mut stored = Vec::new();
        for source in sources {
            match crate::audio::store(&dir, &source) {
                Ok(name) => stored.push(name),
                Err(err) => self.status = err,
            }
        }
        let Some(first) = stored.first().cloned() else {
            return;
        };
        for name in &stored {
            let path = dir.join(name);
            let span = crate::audio::read_span(&path)
                .with_role(crate::audio::SoundRole::Sfx)
                .with_looping(false);
            if let Err(err) = crate::audio::write_span(&path, span) {
                self.status = err;
            }
        }
        let rest = stored.iter().skip(1).cloned().collect::<Vec<_>>();
        let span = crate::audio::LoopSpan::full()
            .with_role(crate::audio::SoundRole::Sfx)
            .with_looping(false);
        match crate::audio::create_playlist(&dir, &first, &rest, span) {
            Ok(file) => {
                self.asset = AssetKind::Sfx;
                self.archived_view = false;
                self.status = format!("{} takes in {file}.", stored.len());
            }
            Err(err) => self.status = err,
        }
    }

    pub fn attach_takes(
        &mut self,
        scenario_file: &str,
        card: &str,
        sources: Vec<std::path::PathBuf>,
    ) {
        let Some(dir) = crate::audio::folder(scenario_file) else {
            self.status = "This scenario has no audio folder.".into();
            return;
        };
        let mut stored = Vec::new();
        for source in sources {
            match crate::audio::store(&dir, &source) {
                Ok(name) => stored.push(name),
                Err(err) => self.status = err,
            }
        }
        if stored.is_empty() {
            if self.status.is_empty() {
                self.status = "No takes were added.".into();
            }
            return;
        }
        let stamp = if card.ends_with(".playlist.json") {
            crate::audio::read_playlist(&dir.join(card)).map(|list| list.span)
        } else {
            Some(crate::audio::read_span(&dir.join(card)))
        };
        if let Some(stamp) = stamp {
            for name in &stored {
                let path = dir.join(name);
                let current = crate::audio::read_span(&path);
                if current.role == crate::audio::SoundRole::Inferred {
                    let _ = crate::audio::write_span(
                        &path,
                        current.with_role(stamp.role).with_looping(stamp.looping),
                    );
                }
            }
        }
        let result = if card.ends_with(".playlist.json") {
            crate::audio::append_takes(&dir, card, &stored)
        } else {
            let span = crate::audio::read_span(&dir.join(card));
            crate::audio::create_playlist(&dir, card, &stored, span)
        };
        match result {
            Ok(file) => {
                self.status = format!("{} takes in {file}.", stored.len());
            }
            Err(err) => self.status = err,
        }
    }

    pub fn store_asset(&mut self, kind: AssetKind, source: std::path::PathBuf) {
        let kind = if kind == AssetKind::Shelf {
            shelf_of(&source)
        } else {
            kind
        };
        let (folder, exts, role) = match kind {
            AssetKind::Sfx => ("audio", AUDIO_EXT, Some(crate::audio::SoundRole::Sfx)),
            AssetKind::Music => ("audio", AUDIO_EXT, Some(crate::audio::SoundRole::Music)),
            AssetKind::Amb | AssetKind::Shelf => {
                ("audio", AUDIO_EXT, Some(crate::audio::SoundRole::Amb))
            }
            AssetKind::Art => ("art", IMAGE_EXT, None),
            AssetKind::Portraits => ("portraits", IMAGE_EXT, None),
            AssetKind::Locations => ("locations", IMAGE_EXT, None),
            AssetKind::Icons => ("icons", IMAGE_EXT, None),
            AssetKind::Docs => ("docs", DOC_EXT, None),
        };
        let Some(dir) = crate::audio::beside_kind(crate::assets::LIBRARY, folder) else {
            self.status = "The library folder could not be opened.".into();
            return;
        };
        let stored = if role.is_some() {
            crate::audio::store(&dir, &source)
        } else {
            crate::audio::store_file(&dir, &source, exts)
        };
        match stored {
            Ok(name) => {
                if let Some(role) = role {
                    let path = dir.join(&name);
                    let span = crate::audio::read_span(&path)
                        .with_role(role)
                        .with_looping(role != crate::audio::SoundRole::Sfx);
                    if let Err(err) = crate::audio::write_span(&path, span) {
                        self.status = err;
                        return;
                    }
                }
                self.asset = kind;
                self.archived_view = false;
                self.status = format!("{name} is in the library.");
            }
            Err(err) => self.status = err,
        }
    }

    pub fn store_loop(&mut self, draft_key: &str, source: std::path::PathBuf) {
        let Some(dir) = self.audio_folder() else {
            self.status = "No scenario audio folder.".into();
            return;
        };
        match crate::audio::store(&dir, &source) {
            Ok(name) => {
                self.audio_menu.clear();
                self.set_draft(draft_key, &name);
                self.status = format!("Stored {name}.");
            }
            Err(err) => self.status = err,
        }
    }

    /// Copy media from another owner into the open scenario's matching shelf.
    pub fn adopt_into_open(&mut self, owner: &str, name: &str, kind: &str) -> Option<String> {
        let open = self.open_scenario()?.file.clone();
        if open.is_empty() || name.is_empty() {
            return None;
        }
        if owner == open {
            return Some(name.to_string());
        }
        let src = match kind {
            "art" | "portraits" | "locations" => crate::audio::picture_path(owner, name),
            _ => crate::audio::beside_kind(owner, kind).map(|dir| dir.join(name)),
        }
        .filter(|path| path.is_file());
        let Some(src) = src else {
            self.status = format!("Missing {name}.");
            return None;
        };
        let dest = crate::audio::beside_kind(&open, kind)?;
        let exts: &[&str] = match kind {
            "audio" => AUDIO_EXT,
            "portraits" | "art" | "locations" => IMAGE_EXT,
            "docs" => DOC_EXT,
            _ => {
                self.status = "Can't store that here.".into();
                return None;
            }
        };
        match crate::audio::store_file(&dest, &src, exts) {
            Ok(stored) => {
                self.status = format!("Copied {stored}.");
                Some(stored)
            }
            Err(err) => {
                self.status = err;
                None
            }
        }
    }

    /// Copy cover art into the open scenario `.art` shelf; returns `file|name`.
    pub fn adopt_scenario_art(&mut self, owner: &str, name: &str) -> Option<String> {
        let open = self.open_scenario()?.file.clone();
        if open.is_empty() || name.is_empty() {
            return None;
        }
        if owner == open {
            if crate::audio::picture_path(&open, name).is_some() {
                return Some(format!("{open}|{name}"));
            }
        }
        let local = self.adopt_into_open(owner, name, "art")?;
        Some(format!("{open}|{local}"))
    }

    /// Copy cover art into the shared library `.art` shelf; returns `library.yaml|name`.
    pub fn adopt_ruleset_art(&mut self, owner: &str, name: &str) -> Option<String> {
        use crate::assets::LIBRARY;
        if name.is_empty() {
            return None;
        }
        if owner == LIBRARY {
            if crate::audio::picture_path(LIBRARY, name).is_some() {
                return Some(format!("{LIBRARY}|{name}"));
            }
        }
        let src = crate::audio::picture_path(owner, name).filter(|path| path.is_file());
        let Some(src) = src else {
            self.status = format!("Missing {name}.");
            return None;
        };
        let dest = crate::audio::beside_kind(LIBRARY, "art")?;
        match crate::audio::store_file(&dest, &src, IMAGE_EXT) {
            Ok(stored) => {
                self.status = format!("Copied {stored}.");
                Some(format!("{LIBRARY}|{stored}"))
            }
            Err(err) => {
                self.status = err;
                None
            }
        }
    }

    pub fn set_book_art(&mut self, art: &str) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        book.art = art.to_string();
        self.dirty = true;
    }

    fn audio_folder(&self) -> Option<std::path::PathBuf> {
        crate::audio::folder(&self.open_scenario()?.file)
    }

    pub fn add_layer(&mut self) {
        self.commit_selection();
        let Selection::Place(id) = self.selection.clone() else {
            return;
        };
        if let Some(place) = self
            .open_scenario_mut()
            .and_then(|scene| scene.places.iter_mut().find(|place| place.id == id))
        {
            place.layers.push(Layer {
                gain: "0.32".into(),
                ..Default::default()
            });
        }
        self.load_fields();
    }

    pub fn remove_layer(&mut self, index: usize) {
        self.commit_selection();
        let Selection::Place(id) = self.selection.clone() else {
            return;
        };
        if let Some(place) = self
            .open_scenario_mut()
            .and_then(|scene| scene.places.iter_mut().find(|place| place.id == id))
        {
            if index < place.layers.len() {
                place.layers.remove(index);
            }
        }
        self.load_fields();
    }

    pub fn add_clock(&mut self) {
        self.commit_selection();
        let Selection::Place(id) = self.selection.clone() else {
            return;
        };
        if let Some(place) = self
            .open_scenario_mut()
            .and_then(|scene| scene.places.iter_mut().find(|place| place.id == id))
        {
            let after = (place.clock.len() + 1).to_string();
            place.clock.push(ClockBeat {
                after_round: after,
                verb: "note".into(),
                ..Default::default()
            });
        }
        self.load_fields();
    }

    pub fn remove_clock(&mut self, index: usize) {
        self.commit_selection();
        let Selection::Place(id) = self.selection.clone() else {
            return;
        };
        if let Some(place) = self
            .open_scenario_mut()
            .and_then(|scene| scene.places.iter_mut().find(|place| place.id == id))
        {
            if index < place.clock.len() {
                place.clock.remove(index);
            }
        }
        self.load_fields();
    }

    pub fn add_item_clock(&mut self) {
        self.commit_selection();
        let Selection::Item(id) = self.selection.clone() else {
            return;
        };
        if let Some(item) = self
            .open_scenario_mut()
            .and_then(|scene| scene.items.iter_mut().find(|item| item.id == id))
        {
            let n = item.clocks.len() + 1;
            item.clocks.push(serde_json::json!({
                "id": format!("clock-{n}"),
                "type": "item",
                "shape": "progress",
                "label": "Edge",
                "when": { "kind": "item_use" },
                "maximum": 6,
                "current": 0,
                "on_fill": { "op": "break_item", "text": "" },
            }));
        }
        self.load_fields();
    }

    pub fn remove_item_clock(&mut self, index: usize) {
        self.commit_selection();
        let Selection::Item(id) = self.selection.clone() else {
            return;
        };
        if let Some(item) = self
            .open_scenario_mut()
            .and_then(|scene| scene.items.iter_mut().find(|item| item.id == id))
        {
            if index < item.clocks.len() {
                item.clocks.remove(index);
            }
        }
        self.load_fields();
    }

    /// Add an on/off cue to the primary ambience bed (`"ambience"`) or one layer (`"layer.{index}"`).
    pub fn add_bed_trigger(&mut self, bed: &str) {
        self.commit_selection();
        let Selection::Place(id) = self.selection.clone() else {
            return;
        };
        if let Some(place) = self
            .open_scenario_mut()
            .and_then(|scene| scene.places.iter_mut().find(|place| place.id == id))
        {
            let trigger = BedTrigger {
                state: "on".into(),
                fade: "in".into(),
                ..Default::default()
            };
            if bed == "ambience" {
                place.ambience_triggers.push(trigger);
            } else if let Some(index) = layer_bed_index(bed) {
                if let Some(layer) = place.layers.get_mut(index) {
                    layer.triggers.push(trigger);
                }
            }
        }
        self.load_fields();
    }

    pub fn remove_bed_trigger(&mut self, bed: &str, index: usize) {
        self.commit_selection();
        let Selection::Place(id) = self.selection.clone() else {
            return;
        };
        if let Some(place) = self
            .open_scenario_mut()
            .and_then(|scene| scene.places.iter_mut().find(|place| place.id == id))
        {
            if bed == "ambience" {
                if index < place.ambience_triggers.len() {
                    place.ambience_triggers.remove(index);
                }
            } else if let Some(layer_index) = layer_bed_index(bed) {
                if let Some(layer) = place.layers.get_mut(layer_index) {
                    if index < layer.triggers.len() {
                        layer.triggers.remove(index);
                    }
                }
            }
        }
        self.load_fields();
    }

    fn fields_of(&self) -> (String, String) {
        match &self.selection {
            Selection::None
            | Selection::ScreenBlock { .. }
            | Selection::StatsOverview
            | Selection::Playthrough(_) => (String::new(), String::new()),
            Selection::Scenario(id) => self
                .scenarios
                .iter()
                .find(|s| s.id == *id)
                .map(|s| (s.title.clone(), s.description.clone()))
                .unwrap_or_default(),
            Selection::Place(id) => self
                .open_scenario()
                .and_then(|s| s.places.iter().find(|p| p.id == *id))
                .map(|p| (p.name.clone(), p.description.clone()))
                .unwrap_or_default(),
            Selection::Feature { place, id } => self
                .open_scenario()
                .and_then(|s| s.places.iter().find(|p| p.id == *place))
                .and_then(|p| p.features.iter().find(|f| f.id == *id))
                .map(|f| (f.name.clone(), f.text.clone()))
                .unwrap_or_default(),
            Selection::Person(id) => self
                .open_scenario()
                .and_then(|s| s.people.iter().find(|p| p.id == *id))
                .map(|p| (p.name.clone(), p.personality.clone()))
                .unwrap_or_default(),
            Selection::Item(id) => self
                .open_scenario()
                .and_then(|s| s.items.iter().find(|p| p.id == *id))
                .map(|p| (p.name.clone(), p.at.clone()))
                .unwrap_or_default(),
            Selection::Fact(id) => self
                .open_scenario()
                .and_then(|s| s.facts.iter().find(|p| p.id == *id))
                .map(|p| (p.id.clone(), p.text.clone()))
                .unwrap_or_default(),
            Selection::Aim(index) => self
                .open_scenario()
                .and_then(|s| s.aims.get(*index))
                .map(|a| (a.name.clone(), a.description.clone()))
                .unwrap_or_default(),
            Selection::Threat(id) => self
                .open_scenario()
                .and_then(|s| s.threats.iter().find(|threat| threat.id == *id))
                .map(|threat| (threat.name.clone(), threat.note.clone()))
                .unwrap_or_default(),
            Selection::Sheet(id) => self
                .open_scenario()
                .and_then(|s| s.sheets.iter().find(|sheet| sheet.id == *id))
                .map(|sheet| (sheet.name.clone(), sheet.note.clone()))
                .unwrap_or_default(),
            Selection::Entry { book, chapter, id } => self
                .books
                .iter()
                .find(|b| b.id == *book)
                .and_then(|b| b.chapters.iter().find(|c| c.id == *chapter))
                .and_then(|c| c.entries.iter().find(|e| e.id == *id))
                .map(|e| (e.title.clone(), e.text.clone()))
                .unwrap_or_default(),
            Selection::KitEntry { kind, id } => self
                .open_book_doc()
                .and_then(|book| book.kit.table(kind).get(id))
                .map(|row| {
                    let name = row
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(id.as_str())
                        .to_string();
                    let notes = row
                        .get("notes")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    (name, notes)
                })
                .unwrap_or_default(),
        }
    }

    pub fn toggle_community(&mut self) {
        self.community_open = !self.community_open;
    }

    pub fn toggle_shop(&mut self) {
        self.shop_open = !self.shop_open;
    }

    pub fn toggle_stuff(&mut self) {
        self.stuff_open = !self.stuff_open;
    }

    fn write_field(&mut self, selection: Selection, name: bool, text: String) {
        self.dirty = true;
        match selection {
            Selection::Scenario(id) => {
                if let Some(scene) = self.scenarios.iter_mut().find(|s| s.id == id) {
                    if name {
                        scene.title = text;
                    } else {
                        scene.description = text;
                    }
                }
            }
            Selection::Place(id) => {
                if let Some(place) = self
                    .open_scenario_mut()
                    .and_then(|s| s.places.iter_mut().find(|p| p.id == id))
                {
                    if name {
                        place.name = text;
                    } else {
                        place.description = text;
                    }
                }
            }
            Selection::Feature { place, id } => {
                if let Some(feature) = self
                    .open_scenario_mut()
                    .and_then(|s| s.places.iter_mut().find(|p| p.id == place))
                    .and_then(|p| p.features.iter_mut().find(|f| f.id == id))
                {
                    if name {
                        feature.name = text;
                    } else {
                        feature.text = text;
                    }
                }
            }
            Selection::Person(id) => {
                if let Some(person) = self
                    .open_scenario_mut()
                    .and_then(|s| s.people.iter_mut().find(|p| p.id == id))
                {
                    if name {
                        person.name = text;
                    } else {
                        person.personality = text;
                    }
                }
            }
            Selection::Item(id) => {
                if let Some(item) = self
                    .open_scenario_mut()
                    .and_then(|s| s.items.iter_mut().find(|p| p.id == id))
                {
                    if name {
                        item.name = text;
                    } else {
                        item.at = text;
                    }
                }
            }
            Selection::Fact(id) => {
                if !name {
                    if let Some(fact) = self
                        .open_scenario_mut()
                        .and_then(|s| s.facts.iter_mut().find(|p| p.id == id))
                    {
                        fact.text = text;
                    }
                }
            }
            Selection::Aim(index) => {
                if let Some(aim) = self.open_scenario_mut().and_then(|s| s.aims.get_mut(index)) {
                    if name {
                        aim.name = text;
                    } else {
                        aim.description = text;
                    }
                }
            }
            Selection::Threat(id) => {
                if let Some(threat) = self
                    .open_scenario_mut()
                    .and_then(|s| s.threats.iter_mut().find(|threat| threat.id == id))
                {
                    if name {
                        threat.name = text;
                    } else {
                        threat.note = text;
                    }
                }
            }
            Selection::Sheet(id) => {
                if let Some(sheet) = self
                    .open_scenario_mut()
                    .and_then(|s| s.sheets.iter_mut().find(|sheet| sheet.id == id))
                {
                    if name {
                        sheet.name = text;
                    } else {
                        sheet.note = text;
                    }
                }
            }
            Selection::Entry { book, chapter, id } => {
                let locked = self
                    .books
                    .iter()
                    .find(|b| b.id == book)
                    .and_then(|b| b.chapters.iter().find(|c| c.id == chapter))
                    .and_then(|c| c.entries.iter().find(|e| e.id == id))
                    .is_some_and(|entry| entry.locked);
                if locked {
                    self.status = "This entry is owned by the rules engine.".into();
                    return;
                }
                self.remember_book(Some(if name { "entry-title" } else { "entry-text" }));
                if let Some(entry) = self
                    .books
                    .iter_mut()
                    .find(|b| b.id == book)
                    .and_then(|b| b.chapters.iter_mut().find(|c| c.id == chapter))
                    .and_then(|c| c.entries.iter_mut().find(|e| e.id == id))
                {
                    if name {
                        entry.title = text;
                    } else {
                        entry.text = text;
                    }
                }
            }
            Selection::None
            | Selection::ScreenBlock { .. }
            | Selection::KitEntry { .. }
            | Selection::StatsOverview
            | Selection::Playthrough(_) => {}
        }
    }

    fn draft_pairs(&self) -> Vec<(String, String)> {
        let mut pairs = Vec::new();
        match &self.selection {
            Selection::Scenario(id) => {
                if let Some(scene) = self.scenarios.iter().find(|scene| scene.id == *id) {
                    scene_pairs(&mut pairs, scene);
                }
            }
            Selection::Place(id) => {
                if let Some(place) = self
                    .open_scenario()
                    .and_then(|scene| scene.places.iter().find(|place| place.id == *id))
                {
                    place_pairs(&mut pairs, place);
                }
            }
            Selection::Feature { place, id } => {
                if let Some(feature) = self
                    .open_scenario()
                    .and_then(|scene| scene.places.iter().find(|row| row.id == *place))
                    .and_then(|place| place.features.iter().find(|feature| feature.id == *id))
                {
                    feature_pairs(&mut pairs, feature);
                }
            }
            Selection::Person(id) => {
                if let Some(person) = self
                    .open_scenario()
                    .and_then(|scene| scene.people.iter().find(|person| person.id == *id))
                {
                    person_pairs(&mut pairs, person);
                }
            }
            Selection::Item(id) => {
                if let Some(item) = self
                    .open_scenario()
                    .and_then(|scene| scene.items.iter().find(|item| item.id == *id))
                {
                    item_pairs(&mut pairs, item);
                }
            }
            Selection::Fact(id) => {
                if let Some(fact) = self
                    .open_scenario()
                    .and_then(|scene| scene.facts.iter().find(|fact| fact.id == *id))
                {
                    pairs.push(("text".into(), fact.text.clone()));
                    pairs.push(("known".into(), fact.known_by.clone()));
                    pairs.push(("gm".into(), bool_text(fact.gm_only)));
                }
            }
            Selection::Aim(index) => {
                if let Some(aim) = self
                    .open_scenario()
                    .and_then(|scene| scene.aims.get(*index))
                {
                    pairs.push(("name".into(), aim.name.clone()));
                    pairs.push(("description".into(), aim.description.clone()));
                    pairs.push(("when".into(), {
                        if aim.when.is_empty() {
                            "start".into()
                        } else {
                            aim.when.clone()
                        }
                    }));
                    pairs.push(("requires_fact".into(), aim.requires_fact.clone()));
                    pairs.push(("update.fact".into(), aim.update_fact.clone()));
                    pairs.push(("update.text".into(), aim.update_text.clone()));
                }
            }
            Selection::Threat(id) => {
                if let Some(threat) = self
                    .open_scenario()
                    .and_then(|scene| scene.threats.iter().find(|threat| threat.id == *id))
                {
                    pairs.push(("name".into(), threat.name.clone()));
                    pairs.push(("place".into(), threat.place.clone()));
                    pairs.push(("trigger".into(), threat.trigger.clone()));
                    pairs.push(("note".into(), threat.note.clone()));
                    pairs.push(("enemies".into(), threat.enemies.clone()));
                    pairs.push(("reward".into(), threat.reward.clone()));
                }
            }
            Selection::Sheet(id) => {
                if let Some(sheet) = self
                    .open_scenario()
                    .and_then(|scene| scene.sheets.iter().find(|sheet| sheet.id == *id))
                {
                    pairs.push(("name".into(), sheet.name.clone()));
                    for field in &sheet.fields {
                        pairs.push((format!("sheet.{}", field.key), field.value.clone()));
                    }
                }
            }
            Selection::None => {
                if let Some(scene) = self.open_scenario() {
                    scene_pairs(&mut pairs, scene);
                }
            }
            Selection::StatsOverview
            | Selection::Playthrough(_)
            | Selection::ScreenBlock { .. } => {}
            Selection::Entry { .. } => {
                if let Some(entry) = self.selected_rule_entry().filter(|entry| !entry.locked) {
                    pairs.extend(
                        entry
                            .editable_fields()
                            .into_iter()
                            .map(|field| (field.key(), field.get(entry).to_owned())),
                    );
                }
            }
            Selection::KitEntry { kind, id } => {
                let editor = self
                    .open_book_doc()
                    .map(|book| book.kit.kind_editor(kind))
                    .unwrap_or_else(|| kind.clone());
                let custom_fields = self
                    .open_book_doc()
                    .map(|book| book.kit.kind_fields(kind))
                    .unwrap_or_default();
                let defaults: Vec<String> = match editor.as_str() {
                    "items" => [
                        "name",
                        "notes",
                        "art",
                        "kind",
                        "light",
                        "lit",
                        "kindles",
                        "effect",
                        "abilities",
                        "text",
                    ]
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                    "npcs" => [
                        "name",
                        "notes",
                        "art",
                        "personality",
                        "motivations",
                        "knowledge",
                        "relationships",
                        "reacts_to",
                    ]
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                    "enemies" => [
                        "name",
                        "notes",
                        "art",
                        "hp",
                        "ac",
                        "to_hit",
                        "damage",
                        "tier",
                        "body_shot",
                        "journal",
                        "resist",
                        "vuln",
                        "attacks",
                        "attack_choice",
                        "attack_table",
                        "weak_points",
                    ]
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                    "puzzles" => [
                        "name",
                        "notes",
                        "art",
                        "opens_with",
                        "opens_with_feature",
                        "requires_fact",
                        "hint",
                        "force",
                        "force_label",
                        "force_ability",
                        "force_tag",
                        "force_dc",
                        "force_partial",
                        "force_success",
                        "force_fail",
                        "force_partial_damage",
                        "force_fail_damage",
                        "elements",
                    ]
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
                    "tokens" => ["name", "notes", "art", "type", "effect", "plays"]
                        .into_iter()
                        .map(str::to_string)
                        .collect(),
                    _ => {
                        let mut keys = vec!["name".into(), "notes".into(), "art".into()];
                        for field in custom_fields {
                            if !keys.iter().any(|k| k == &field) {
                                keys.push(field);
                            }
                        }
                        keys
                    }
                };
                for key in defaults {
                    pairs.push((key, String::new()));
                }
                pairs.push(("kit-entry-id".into(), id.clone()));
                if let Some(row) = self
                    .open_book_doc()
                    .and_then(|book| book.kit.table(kind).get(id))
                {
                    if let Some(obj) = row.as_object() {
                        for (key, value) in obj {
                            if key == "id" {
                                continue;
                            }
                            let text = match value {
                                serde_json::Value::String(s) => s.clone(),
                                serde_json::Value::Bool(b) => b.to_string(),
                                serde_json::Value::Number(n) => n.to_string(),
                                other
                                    if key == "elements"
                                        || key == "plays"
                                        || key == "abilities"
                                        || key == "attack_table"
                                        || key == "attacks"
                                        || key == "attack_choice"
                                        || key == "weak_points"
                                        || key == "resist"
                                        || key == "vuln"
                                        || key == "effect" =>
                                {
                                    serde_json::to_string_pretty(other)
                                        .unwrap_or_else(|_| other.to_string())
                                }
                                _ if matches!(
                                    key.as_str(),
                                    "knowledge" | "relationships" | "reacts_to"
                                ) =>
                                {
                                    kit_field_to_text(row, key)
                                }
                                other => other.to_string(),
                            };
                            if let Some(slot) = pairs.iter_mut().find(|(k, _)| k == key) {
                                slot.1 = text;
                            } else {
                                pairs.push((key.clone(), text));
                            }
                        }
                    }
                }
            }
        }
        pairs
    }

    pub fn commit_selection(&mut self) {
        if self
            .open_scenario()
            .is_some_and(|scene| scene.built_in && !self.catalog_owner())
            && matches!(
                self.selection,
                Selection::Scenario(_)
                    | Selection::Place(_)
                    | Selection::Feature { .. }
                    | Selection::Person(_)
                    | Selection::Item(_)
                    | Selection::Fact(_)
                    | Selection::Aim(_)
                    | Selection::Threat(_)
                    | Selection::Sheet(_)
            )
        {
            self.status = "Catalog scenario — make a copy to edit.".into();
            return;
        }
        let drafts: HashMap<String, String> = self
            .drafts
            .iter()
            .map(|(key, edit)| (key.clone(), edit.text.clone()))
            .collect();
        let selection = self.selection.clone();
        let get = |key: &str| drafts.get(key).cloned().unwrap_or_default();
        self.dirty = true;
        match selection {
            Selection::Scenario(id) => {
                if let Some(scene) = self.scenarios.iter_mut().find(|scene| scene.id == id) {
                    scene.title = get("name");
                    scene.description = get("description");
                    scene.setup = get("setup");
                    scene.voice = get("voice");
                    scene.art = get("art");
                    let starting = get("starting");
                    if scene.places.iter().any(|place| place.id == starting) {
                        scene.starting = starting;
                    }
                    let ending = get("ending");
                    if ending.is_empty() || scene.places.iter().any(|place| place.id == ending) {
                        scene.ending = ending;
                    }
                }
            }
            Selection::Place(id) => {
                if let Some(place) = self
                    .open_scenario_mut()
                    .and_then(|scene| scene.places.iter_mut().find(|place| place.id == id))
                {
                    place.name = get("name");
                    place.description = get("description");
                    place.ambience = get("ambience");
                    place.ambience_gain = get("ambience_gain");
                    place.music = get("music");
                    place.music_gain = get("music_gain");
                    place.surface = get("surface");
                    place.climate = get("climate");
                    place.environment = get("environment");
                    read_triggers(&get, "ambience.trigger", &mut place.ambience_triggers);
                    for (index, layer) in place.layers.iter_mut().enumerate() {
                        layer.file = get(&format!("layer.{index}.file"));
                        layer.gain = get(&format!("layer.{index}.gain"));
                        read_triggers(&get, &format!("layer.{index}.trigger"), &mut layer.triggers);
                    }
                    for (index, beat) in place.clock.iter_mut().enumerate() {
                        beat.after_round = get(&format!("clock.{index}.after"));
                        beat.verb = get(&format!("clock.{index}.verb"));
                        beat.encounter = get(&format!("clock.{index}.encounter"));
                        beat.text = get(&format!("clock.{index}.text"));
                        beat.climate = get(&format!("clock.{index}.climate"));
                        beat.stinger = get(&format!("clock.{index}.stinger"));
                        beat.chance = get(&format!("clock.{index}.chance"));
                        beat.miss_text = get(&format!("clock.{index}.miss_text"));
                        beat.status = get(&format!("clock.{index}.status"));
                        beat.rounds = get(&format!("clock.{index}.rounds"));
                        beat.event = get(&format!("clock.{index}.event"));
                        beat.ability = get(&format!("clock.{index}.ability"));
                    }
                    // Unlocked exits stay as plain map edges; only locked doors keep metadata.
                    place.doors.retain(|door| place.exits.contains(&door.to));
                    for exit in place.exits.clone() {
                        let locked = get(&format!("door.{exit}.locked")) == "true";
                        if locked {
                            let force_ability = get(&format!("door.{exit}.force.ability"));
                            let force_cost_ability = {
                                let cost = get(&format!("door.{exit}.force.cost_ability"));
                                if cost.trim().is_empty() {
                                    force_ability.clone()
                                } else {
                                    cost
                                }
                            };
                            let door = Door {
                                to: exit.clone(),
                                locked: true,
                                template_id: get(&format!("door.{exit}.template_id")),
                                opens_with: get(&format!("door.{exit}.opens")),
                                opens_with_feature: get(&format!("door.{exit}.feature")),
                                requires_fact: get(&format!("door.{exit}.fact")),
                                hint: get(&format!("door.{exit}.hint")),
                                force: get(&format!("door.{exit}.force")) == "true",
                                force_label: get(&format!("door.{exit}.force.label")),
                                force_ability,
                                force_tag: get(&format!("door.{exit}.force.tag")),
                                force_dc: get(&format!("door.{exit}.force.dc")),
                                force_partial: get(&format!("door.{exit}.force.partial")),
                                force_cost_ability,
                                force_cost: get(&format!("door.{exit}.force.cost")),
                                force_fail: get(&format!("door.{exit}.force.fail")),
                                force_partial_line: get(&format!("door.{exit}.force.partial_line")),
                                force_success: get(&format!("door.{exit}.force.success")),
                                force_partial_damage: get(&format!(
                                    "door.{exit}.force.partial_damage"
                                )),
                                force_fail_damage: get(&format!("door.{exit}.force.fail_damage")),
                            };
                            if let Some(row) = place.doors.iter_mut().find(|door| door.to == exit) {
                                *row = door;
                            } else {
                                place.doors.push(door);
                            }
                        } else {
                            place.doors.retain(|door| door.to != exit);
                        }
                    }
                }
                self.note_json("Environment shifts", &get("environment"));
            }
            Selection::Feature { place, id } => {
                if let Some(feature) = self
                    .open_scenario_mut()
                    .and_then(|scene| scene.places.iter_mut().find(|row| row.id == place))
                    .and_then(|place| place.features.iter_mut().find(|feature| feature.id == id))
                {
                    feature.name = get("name");
                    feature.text = get("text");
                    feature.words = get("words");
                    feature.hidden = get("hidden") == "true";
                    feature.check.ability = get("ability");
                    feature.check.tag = get("tag");
                    feature.check.dc = get("dc");
                    feature.check.partial = get("partial");
                    feature.prose.fail = get("prose.fail");
                    feature.prose.partial = get("prose.partial");
                    feature.prose.open = get("prose.open");
                    feature.fail_sound = sound_from(&get, "fail");
                    feature.partial_sound = sound_from(&get, "partial");
                    feature.open_sound = sound_from(&get, "open");
                    feature.requires_item = get("requires_item");
                    feature.blocked_by = get("blocked_by");
                    feature.text_unblocked = get("text_unblocked");
                    feature.wake_encounter = get("wake_encounter");
                }
            }
            Selection::Person(id) => {
                let line_keys: Vec<String> = drafts
                    .keys()
                    .filter_map(|key| key.strip_prefix("line.").map(str::to_string))
                    .collect();
                if let Some(person) = self
                    .open_scenario_mut()
                    .and_then(|scene| scene.people.iter_mut().find(|person| person.id == id))
                {
                    person.name = get("name");
                    person.template_id = get("template_id");
                    person.place = get("place");
                    person.portrait = get("portrait");
                    person.personality = get("personality");
                    person.motivations = get("motivations");
                    person.knowledge = get("knowledge");
                    person.relationships = get("relationships");
                    person.reacts_to = get("reacts");
                    person.plea_dc = get("plea_dc");
                    person.knife_dc = get("knife_dc");
                    person.knife = KnifeRoutes {
                        revealed_by: get("knife.revealed_by"),
                        ask_ability: get("knife.ask.ability"),
                        ask_cost: get("knife.ask.cost"),
                        force_ability: get("knife.force.ability"),
                        force_dc: get("knife.force.dc"),
                        force_cost: get("knife.force.cost"),
                        force_needs_refusal: get("knife.force.needs_refusal") == "true",
                    };
                    let mut keys = NPC_LINES
                        .iter()
                        .map(|key| (*key).to_string())
                        .collect::<Vec<_>>();
                    for key in line_keys {
                        if !keys.iter().any(|row| row == &key) {
                            keys.push(key);
                        }
                    }
                    person.lines = keys
                        .into_iter()
                        .map(|key| {
                            let text = get(&format!("line.{key}"));
                            (key, text)
                        })
                        .collect();
                    person.sounds = NPC_LINES
                        .iter()
                        .map(|key| ((*key).to_string(), sound_from(&get, key)))
                        .collect();
                }
            }
            Selection::Item(id) => {
                let clock_count = self
                    .open_scenario()
                    .and_then(|scene| scene.items.iter().find(|item| item.id == id))
                    .map(|item| item.clocks.len())
                    .unwrap_or(0);
                let mut when_docs: Vec<Option<serde_json::Value>> = Vec::with_capacity(clock_count);
                for index in 0..clock_count {
                    let when_kind = get(&format!("eclock.{index}.when_kind"));
                    if when_kind.is_empty() {
                        when_docs.push(None);
                        continue;
                    }
                    let params = self.world_trigger_params(&when_kind);
                    let mut when = serde_json::Map::new();
                    when.insert("kind".into(), serde_json::Value::String(when_kind));
                    for param in params {
                        let value = get(&format!("eclock.{index}.when_{param}"));
                        if value.is_empty() {
                            continue;
                        }
                        if matches!(param.as_str(), "value" | "n") {
                            if let Ok(n) = value.parse::<i64>() {
                                when.insert(param, serde_json::json!(n));
                                continue;
                            }
                        }
                        when.insert(param, serde_json::Value::String(value));
                    }
                    when_docs.push(Some(serde_json::Value::Object(when)));
                }
                if let Some(item) = self
                    .open_scenario_mut()
                    .and_then(|scene| scene.items.iter_mut().find(|item| item.id == id))
                {
                    item.name = get("name");
                    item.template_id = get("template_id");
                    item.kind = {
                        let kind = get("kind");
                        if kind.is_empty() {
                            "generic".into()
                        } else {
                            kind
                        }
                    };
                    item.at = get("at");
                    item.feature = get("feature");
                    item.tucked = get("tucked") == "true";
                    item.light = get("light").trim().parse::<i64>().unwrap_or(0).max(0);
                    item.lit = (get("lit") == "false").then_some(false);
                    item.kindles = get("kindles") == "true";
                    item.note = get("found");
                    item.text = get("text");
                    item.journal = get("journal");
                    item.discovers = get("discovers");
                    item.effect = get("effect");
                    item.abilities = get("abilities");
                    item.read_sound = sound_from(&get, "read");
                    item.take_sound = sound_from(&get, "take");
                    let count = item.clocks.len();
                    for index in 0..count {
                        let Some(clock) = item.clocks.get_mut(index) else {
                            continue;
                        };
                        let obj = clock.as_object_mut();
                        let Some(obj) = obj else { continue };
                        let id = get(&format!("eclock.{index}.id"));
                        if !id.is_empty() {
                            obj.insert("id".into(), serde_json::Value::String(id));
                        }
                        let ctype = get(&format!("eclock.{index}.type"));
                        if !ctype.is_empty() {
                            obj.insert("type".into(), serde_json::Value::String(ctype));
                        }
                        let shape = get(&format!("eclock.{index}.shape"));
                        if !shape.is_empty() {
                            obj.insert("shape".into(), serde_json::Value::String(shape));
                        }
                        let visibility = get(&format!("eclock.{index}.visibility"));
                        if visibility.is_empty() {
                            obj.remove("visibility");
                        } else {
                            obj.insert("visibility".into(), serde_json::Value::String(visibility));
                        }
                        obj.insert(
                            "label".into(),
                            serde_json::Value::String(get(&format!("eclock.{index}.label"))),
                        );
                        if let Some(Some(when)) = when_docs.get(index) {
                            obj.insert("when".into(), when.clone());
                        }
                        let maximum = get(&format!("eclock.{index}.maximum"));
                        if !maximum.is_empty() {
                            if let Ok(n) = maximum.parse::<i64>() {
                                obj.insert("maximum".into(), serde_json::json!(n));
                            } else {
                                obj.insert("maximum".into(), serde_json::Value::String(maximum));
                            }
                        }
                        let mut on_fill = obj
                            .get("on_fill")
                            .and_then(|v| v.as_object())
                            .cloned()
                            .unwrap_or_default();
                        let op = get(&format!("eclock.{index}.on_fill_op"));
                        if !op.is_empty() {
                            on_fill.insert("op".into(), serde_json::Value::String(op));
                        }
                        on_fill.insert(
                            "text".into(),
                            serde_json::Value::String(get(&format!("eclock.{index}.on_fill_text"))),
                        );
                        let stinger = get(&format!("eclock.{index}.on_fill_stinger"));
                        if stinger.is_empty() {
                            on_fill.remove("stinger");
                        } else {
                            on_fill.insert("stinger".into(), serde_json::Value::String(stinger));
                        }
                        for key in ["climate", "encounter", "status", "event", "ability"] {
                            let value = get(&format!("eclock.{index}.on_fill_{key}"));
                            if value.is_empty() {
                                on_fill.remove(key);
                            } else {
                                on_fill.insert(key.into(), serde_json::Value::String(value));
                            }
                        }
                        let rounds = get(&format!("eclock.{index}.on_fill_rounds"));
                        if rounds.is_empty() {
                            on_fill.remove("rounds");
                        } else if let Ok(n) = rounds.parse::<i64>() {
                            on_fill.insert("rounds".into(), serde_json::json!(n));
                        } else {
                            on_fill.insert("rounds".into(), serde_json::Value::String(rounds));
                        }
                        let chance = get(&format!("eclock.{index}.chance"));
                        if chance.is_empty() {
                            on_fill.remove("chance");
                        } else if let Ok(n) = chance.parse::<f64>() {
                            on_fill.insert("chance".into(), serde_json::json!(n));
                        } else {
                            on_fill.insert("chance".into(), serde_json::Value::String(chance));
                        }
                        let miss = get(&format!("eclock.{index}.miss_text"));
                        if miss.is_empty() {
                            on_fill.remove("miss_text");
                        } else {
                            on_fill.insert("miss_text".into(), serde_json::Value::String(miss));
                        }
                        obj.insert("on_fill".into(), serde_json::Value::Object(on_fill));
                    }
                }
                self.note_json("Effect", &get("effect"));
                self.note_json("Abilities", &get("abilities"));
            }
            Selection::Fact(id) => {
                if let Some(fact) = self
                    .open_scenario_mut()
                    .and_then(|scene| scene.facts.iter_mut().find(|fact| fact.id == id))
                {
                    fact.text = get("text");
                    fact.known_by = get("known");
                    fact.gm_only = get("gm") == "true";
                }
            }
            Selection::Aim(index) => {
                if let Some(aim) = self
                    .open_scenario_mut()
                    .and_then(|scene| scene.aims.get_mut(index))
                {
                    aim.name = get("name");
                    aim.description = get("description");
                    aim.when = get("when");
                    aim.requires_fact = get("requires_fact");
                    aim.update_fact = get("update.fact");
                    aim.update_text = get("update.text");
                }
            }
            Selection::Threat(id) => {
                self.apply_enemy_clock_drafts_to_enemies();
                let enemies = self
                    .drafts
                    .get("enemies")
                    .map(|d| d.text.clone())
                    .unwrap_or_default();
                if let Some(threat) = self
                    .open_scenario_mut()
                    .and_then(|scene| scene.threats.iter_mut().find(|threat| threat.id == id))
                {
                    threat.name = get("name");
                    threat.place = get("place");
                    threat.trigger = get("trigger");
                    threat.note = get("note");
                    threat.enemies = enemies.clone();
                    threat.reward = get("reward");
                }
                self.note_json("Enemies", &enemies);
                self.note_json("Reward", &get("reward"));
            }
            Selection::Sheet(id) => {
                if let Some(sheet) = self
                    .open_scenario_mut()
                    .and_then(|scene| scene.sheets.iter_mut().find(|sheet| sheet.id == id))
                {
                    sheet.name = get("name");
                    for field in &mut sheet.fields {
                        field.value = get(&format!("sheet.{}", field.key));
                    }
                    sheet.note = sheet
                        .fields
                        .iter()
                        .filter(|field| {
                            matches!(field.key.as_str(), "hp" | "ac" | "sanity" | "luck")
                        })
                        .map(|field| format!("{} {}", field.key, field.value))
                        .collect::<Vec<_>>()
                        .join("\n");
                }
            }
            Selection::None if drafts.contains_key("name") => {
                if let Some(scene) = self.open_scenario_mut() {
                    scene.title = get("name");
                    scene.description = get("description");
                    scene.setup = get("setup");
                    scene.voice = get("voice");
                    scene.art = get("art");
                    let starting = get("starting");
                    if scene.places.iter().any(|place| place.id == starting) {
                        scene.starting = starting;
                    }
                    let ending = get("ending");
                    if ending.is_empty() || scene.places.iter().any(|place| place.id == ending) {
                        scene.ending = ending;
                    }
                }
            }
            Selection::KitEntry { kind, id } => {
                let Some(book_id) = self.book.clone() else {
                    self.dirty = false;
                    return;
                };
                let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) else {
                    self.dirty = false;
                    return;
                };
                let Some(row) = book.kit.table_mut(&kind).get_mut(&id) else {
                    self.dirty = false;
                    return;
                };
                let Some(obj) = row.as_object_mut() else {
                    self.dirty = false;
                    return;
                };
                obj.insert("id".into(), id.clone().into());
                for (key, value) in &drafts {
                    if key == "id"
                        || key == "kit-entry-id"
                        || key.starts_with('_')
                        || key.starts_with("pe.")
                        || key.starts_with("ab.")
                        || key.starts_with("fx.")
                        || key.starts_with("pl.")
                        || key.starts_with("at.")
                        || key.starts_with("wp.")
                        || key.starts_with("er.")
                    {
                        continue;
                    }
                    let trimmed = value.trim();
                    if trimmed.is_empty() {
                        obj.remove(key);
                        continue;
                    }
                    if matches!(key.as_str(), "knowledge" | "relationships" | "reacts_to") {
                        obj.insert(key.clone(), text_to_kit_value(value));
                        continue;
                    }
                    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(trimmed) {
                        obj.insert(key.clone(), parsed);
                    } else if trimmed == "true" || trimmed == "false" {
                        obj.insert(key.clone(), (trimmed == "true").into());
                    } else if let Ok(n) = trimmed.parse::<i64>() {
                        obj.insert(key.clone(), n.into());
                    } else {
                        obj.insert(key.clone(), trimmed.into());
                    }
                }
                if let Some(name) = drafts
                    .get("name")
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                {
                    obj.insert("name".into(), name.into());
                }
            }
            // Entry / screen-block edits write through their own handlers; do not
            // clear dirty just because commit_selection was invoked with them selected.
            Selection::None
            | Selection::Entry { .. }
            | Selection::ScreenBlock { .. }
            | Selection::StatsOverview
            | Selection::Playthrough(_) => {}
        }
    }

    fn note_json(&mut self, label: &str, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        if serde_json::from_str::<serde_json::Value>(trimmed).is_err() {
            self.status = format!("{label} is not valid JSON yet.");
        }
    }

    /// Ruleset Kit for the open scenario's ruleset, when that book is on the shelf.
    pub fn scenario_kit(&self) -> Option<&RulesKit> {
        let ruleset = self.open_scenario()?.ruleset.as_str();
        self.books
            .iter()
            .find(|book| book.id == ruleset)
            .map(|book| &book.kit)
    }

    fn scenario_kit_mut(&mut self) -> Option<&mut RulesKit> {
        let ruleset = self.open_scenario()?.ruleset.clone();
        self.books
            .iter_mut()
            .find(|book| book.id == ruleset)
            .map(|book| &mut book.kit)
    }

    /// The selected item's Light: its draft, else its Kit template's.
    pub fn selected_item_light(&self) -> i64 {
        let Selection::Item(id) = &self.selection else {
            return 0;
        };
        let own = self
            .drafts
            .get("light")
            .and_then(|edit| edit.text.trim().parse::<i64>().ok())
            .unwrap_or(0);
        if own > 0 {
            return own;
        }
        let Some(item) = self
            .open_scenario()
            .and_then(|s| s.items.iter().find(|i| &i.id == id))
        else {
            return 0;
        };
        self.scenario_kit()
            .and_then(|kit| kit.table("items").get(&item.template_id))
            .and_then(|row| row.get("light"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
    }

    pub fn kit_template_names(&self, kind: &str) -> Vec<(String, String)> {
        let Some(kit) = self.scenario_kit() else {
            return Vec::new();
        };
        kit.table(kind)
            .iter()
            .map(|(id, row)| {
                let name = row
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id.as_str())
                    .to_string();
                (id.clone(), name)
            })
            .collect()
    }

    /// Stamp a Kit template into the open scenario as a new instance.
    pub fn stamp_from_kit(&mut self, kind: &str, template_id: &str) {
        if self.refuse_locked_scenario() {
            return;
        }
        let Some(template) = self
            .scenario_kit()
            .and_then(|kit| kit.table(kind).get(template_id).cloned())
        else {
            self.status = format!("No kit entry `{template_id}`.");
            return;
        };
        let name = template
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(template_id)
            .to_string();
        match kind {
            "npcs" => {
                let Some(scene) = self.open_scenario_mut() else {
                    return;
                };
                let ids: Vec<_> = scene.people.iter().map(|p| p.id.clone()).collect();
                let id = fresh_id(&ids, "person");
                scene.people.push(Person {
                    id: id.clone(),
                    name: name.clone(),
                    template_id: template_id.into(),
                    personality: str_field(&template, "personality"),
                    motivations: str_field(&template, "motivations"),
                    knowledge: kit_field_to_text(&template, "knowledge"),
                    relationships: kit_field_to_text(&template, "relationships"),
                    reacts_to: kit_field_to_text(&template, "reacts_to"),
                    ..Person::default()
                });
                self.section = Section::People;
                self.selection = Selection::Person(id);
            }
            "items" => {
                let Some(scene) = self.open_scenario_mut() else {
                    return;
                };
                let ids: Vec<_> = scene.items.iter().map(|p| p.id.clone()).collect();
                let id = fresh_id(&ids, "item");
                let kind_name = str_field(&template, "kind");
                scene.items.push(Item {
                    id: id.clone(),
                    name: name.clone(),
                    template_id: template_id.into(),
                    kind: if kind_name.is_empty() {
                        "generic".into()
                    } else {
                        kind_name
                    },
                    effect: str_field(&template, "effect"),
                    abilities: kit_field_to_text(&template, "abilities"),
                    text: str_field(&template, "text"),
                    ..Item::default()
                });
                self.section = Section::Items;
                self.selection = Selection::Item(id);
            }
            "enemies" => {
                let Some(scene) = self.open_scenario_mut() else {
                    return;
                };
                let ids: Vec<_> = scene.threats.iter().map(|t| t.id.clone()).collect();
                let id = fresh_id(&ids, "threat");
                let mut enemy = template.clone();
                if let Some(obj) = enemy.as_object_mut() {
                    obj.insert("id".into(), format!("{id}-foe").into());
                    obj.insert("template_id".into(), template_id.into());
                    obj.insert("name".into(), name.clone().into());
                }
                scene.threats.push(Threat {
                    id: id.clone(),
                    name: name.clone(),
                    enemies: serde_json::to_string_pretty(&[enemy]).unwrap_or_else(|_| "[]".into()),
                    ..Threat::default()
                });
                self.section = Section::Flow;
                self.selection = Selection::Threat(id);
            }
            "tokens" => {
                let Some(scene) = self.open_scenario_mut() else {
                    return;
                };
                let ids: Vec<_> = scene.items.iter().map(|p| p.id.clone()).collect();
                let id = fresh_id(&ids, "token");
                scene.items.push(Item {
                    id: id.clone(),
                    name: name.clone(),
                    template_id: template_id.into(),
                    kind: "card".into(),
                    effect: str_field(&template, "effect"),
                    abilities: kit_field_to_text(&template, "plays"),
                    ..Item::default()
                });
                self.section = Section::Items;
                self.selection = Selection::Item(id);
            }
            _ => {
                self.status = format!("Can't add {kind} from the kit yet.");
                return;
            }
        }
        self.dirty = true;
        self.load_fields();
        self.status = format!("Added {name}.");
    }

    /// Explicit promote: copy the selected scenario instance into the ruleset Kit.
    pub fn promote_selection_to_kit(&mut self) {
        let selection = self.selection.clone();
        let ruleset = match self.open_scenario() {
            Some(scene) => scene.ruleset.clone(),
            None => {
                self.status = "Open a scenario first.".into();
                return;
            }
        };
        if !self.books.iter().any(|book| book.id == ruleset) {
            self.status = format!("Ruleset {ruleset} isn't on the shelf.");
            return;
        }
        let (kind, entry) = match selection {
            Selection::Person(id) => {
                let Some(person) = self
                    .open_scenario()
                    .and_then(|s| s.people.iter().find(|p| p.id == id))
                    .cloned()
                else {
                    return;
                };
                let tid = if person.template_id.is_empty() {
                    slug(&person.name)
                } else {
                    person.template_id.clone()
                };
                let tid = if tid.is_empty() {
                    person.id.clone()
                } else {
                    tid
                };
                (
                    "npcs",
                    serde_json::json!({
                        "id": tid,
                        "name": person.name,
                        "personality": person.personality,
                        "motivations": person.motivations,
                        "knowledge": text_to_kit_value(&person.knowledge),
                        "relationships": text_to_kit_value(&person.relationships),
                        "reacts_to": text_to_kit_value(&person.reacts_to),
                    }),
                )
            }
            Selection::Item(id) => {
                let Some(item) = self
                    .open_scenario()
                    .and_then(|s| s.items.iter().find(|p| p.id == id))
                    .cloned()
                else {
                    return;
                };
                let tid = if item.template_id.is_empty() {
                    slug(&item.name)
                } else {
                    item.template_id.clone()
                };
                let tid = if tid.is_empty() { item.id.clone() } else { tid };
                let kind = if item.kind == "card" {
                    "tokens"
                } else {
                    "items"
                };
                let preserved_light = self
                    .scenario_kit()
                    .and_then(|kit| kit.table(kind).get(&tid))
                    .and_then(|row| row.get("light").cloned())
                    .filter(|value| !value.is_null());
                let entry = if kind == "tokens" {
                    serde_json::json!({
                        "id": tid,
                        "name": item.name,
                        "effect": item.effect,
                        "plays": text_to_kit_value(&item.abilities),
                        "text": item.text,
                        "notes": item.note,
                    })
                } else {
                    let mut map = serde_json::Map::from_iter([
                        ("id".into(), tid.clone().into()),
                        ("name".into(), item.name.clone().into()),
                        ("kind".into(), item.kind.clone().into()),
                        ("effect".into(), item.effect.clone().into()),
                        ("abilities".into(), text_to_kit_value(&item.abilities)),
                        ("text".into(), item.text.clone().into()),
                        ("notes".into(), item.note.clone().into()),
                    ]);
                    if let Some(light) = preserved_light {
                        map.insert("light".into(), light);
                    }
                    serde_json::Value::Object(map)
                };
                (kind, entry)
            }
            Selection::Threat(id) => {
                let Some(threat) = self
                    .open_scenario()
                    .and_then(|s| s.threats.iter().find(|t| t.id == id))
                    .cloned()
                else {
                    return;
                };
                let Ok(enemies) = serde_json::from_str::<Vec<serde_json::Value>>(&threat.enemies)
                else {
                    self.status = "Enemy list isn't valid JSON.".into();
                    return;
                };
                let Some(first) = enemies.first().cloned() else {
                    self.status = "No enemies on this threat.".into();
                    return;
                };
                let tid = first
                    .get("template_id")
                    .and_then(|v| v.as_str())
                    .or_else(|| first.get("id").and_then(|v| v.as_str()))
                    .map(str::to_string)
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| slug(&threat.name));
                let mut entry = first;
                if let Some(obj) = entry.as_object_mut() {
                    obj.insert("id".into(), tid.clone().into());
                    if !obj.contains_key("name") {
                        obj.insert("name".into(), threat.name.clone().into());
                    }
                }
                ("enemies", entry)
            }
            _ => {
                self.status = "Select a person, item, or threat.".into();
                return;
            }
        };
        let tid = entry
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("entry")
            .to_string();
        let name = entry
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(tid.as_str())
            .to_string();
        if let Some(kit) = self.scenario_kit_mut() {
            kit.table_mut(kind).insert(tid.clone(), entry);
        }
        // Keep the instance linked to the template.
        let link = self.selection.clone();
        match link {
            Selection::Person(id) => {
                if let Some(person) = self
                    .open_scenario_mut()
                    .and_then(|s| s.people.iter_mut().find(|p| p.id == id))
                {
                    person.template_id = tid.clone();
                }
            }
            Selection::Item(id) => {
                if let Some(item) = self
                    .open_scenario_mut()
                    .and_then(|s| s.items.iter_mut().find(|p| p.id == id))
                {
                    item.template_id = tid.clone();
                }
            }
            _ => {}
        }
        self.dirty = true;
        self.status = format!("Added {name} to the kit. Save the ruleset.");
    }
}

fn str_field(row: &serde_json::Value, key: &str) -> String {
    row.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

fn split_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// Scenario text (newline list or JSON) → value stored on a kit row.
fn text_to_kit_value(text: &str) -> serde_json::Value {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return serde_json::Value::Array(vec![]);
    }
    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(trimmed) {
        return parsed;
    }
    serde_json::Value::Array(
        split_lines(text)
            .into_iter()
            .map(serde_json::Value::String)
            .collect(),
    )
}

/// Kit row field → text shown in the scenario editor.
fn kit_field_to_text(row: &serde_json::Value, key: &str) -> String {
    match row.get(key) {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(items)) if items.iter().all(|v| v.is_string()) => items
            .iter()
            .filter_map(|v| v.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        Some(serde_json::Value::Array(items)) => {
            serde_json::to_string_pretty(&serde_json::Value::Array(items.clone()))
                .unwrap_or_default()
        }
        Some(value) => serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string()),
    }
}

fn is_zero_light(value: &i64) -> bool {
    *value == 0
}

fn bool_text(value: bool) -> String {
    if value { "true".into() } else { "false".into() }
}

fn layer_bed_index(bed: &str) -> Option<usize> {
    bed.strip_prefix("layer.")?.parse().ok()
}

fn read_triggers(get: &impl Fn(&str) -> String, prefix: &str, triggers: &mut [BedTrigger]) {
    for (index, trigger) in triggers.iter_mut().enumerate() {
        trigger.event = get(&format!("{prefix}.{index}.event"));
        trigger.state = get(&format!("{prefix}.{index}.state"));
        trigger.fade = get(&format!("{prefix}.{index}.fade"));
    }
}

fn write_triggers(pairs: &mut Vec<(String, String)>, prefix: &str, triggers: &[BedTrigger]) {
    for (index, trigger) in triggers.iter().enumerate() {
        pairs.push((format!("{prefix}.{index}.event"), trigger.event.clone()));
        pairs.push((format!("{prefix}.{index}.state"), trigger.state.clone()));
        pairs.push((format!("{prefix}.{index}.fade"), trigger.fade.clone()));
    }
}

/// Clock beats, exits, and feature results on the open scenario.
///
/// Ids are `clock:{place}:{index}`, `exit:{from}:{to}`, and
/// `feature:{place}:{feature}:fail|partial|open`.
pub fn scenario_events(scene: &Scenario) -> Vec<(String, String)> {
    let place_name = |id: &str| -> String {
        scene
            .places
            .iter()
            .find(|place| place.id == id)
            .map(|place| {
                let name = place.name.trim();
                if name.is_empty() {
                    place.id.clone()
                } else {
                    name.to_string()
                }
            })
            .unwrap_or_else(|| id.to_string())
    };
    let mut events = Vec::new();
    for place in &scene.places {
        let here = place_name(&place.id);
        for (index, beat) in place.clock.iter().enumerate() {
            let id = format!("clock:{}:{index}", place.id);
            let mut label = format!("Clock · {here} · beat {}", index + 1);
            let text = beat.text.trim();
            if !text.is_empty() {
                let line = text.lines().next().unwrap_or(text).trim();
                let clip: String = line.chars().take(56).collect();
                label.push_str(" · ");
                label.push_str(&clip);
                if line.chars().count() > 56 {
                    label.push('…');
                }
            }
            events.push((id, label));
        }
        for exit in &place.exits {
            let id = format!("exit:{}:{exit}", place.id);
            events.push((id, format!("Exit · {here} to {}", place_name(exit))));
        }
        for feature in &place.features {
            let name = feature.name.trim();
            let feature_name = if name.is_empty() {
                feature.id.clone()
            } else {
                name.to_string()
            };
            for (slug, word) in [("fail", "Fail"), ("partial", "Partial"), ("open", "Open")] {
                let id = format!("feature:{}:{}:{slug}", place.id, feature.id);
                events.push((id, format!("{here} · {feature_name} · {word}")));
            }
        }
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    for (_, label) in &events {
        *counts.entry(label.clone()).or_insert(0) += 1;
    }
    for (id, label) in &mut events {
        if counts.get(label.as_str()).copied().unwrap_or(0) > 1 {
            label.push_str(" · ");
            label.push_str(id);
        }
    }
    events
}

fn sound_from(get: &impl Fn(&str) -> String, key: &str) -> Sound {
    Sound {
        file: get(&format!("sound.{key}")),
        gain: get(&format!("gain.{key}")),
    }
}

fn scene_pairs(pairs: &mut Vec<(String, String)>, scene: &Scenario) {
    pairs.push(("name".into(), scene.title.clone()));
    pairs.push(("description".into(), scene.description.clone()));
    pairs.push(("setup".into(), scene.setup.clone()));
    pairs.push(("voice".into(), scene.voice.clone()));
    pairs.push(("art".into(), scene.art.clone()));
    pairs.push(("starting".into(), scene.starting.clone()));
    pairs.push(("ending".into(), scene.ending.clone()));
}

fn place_pairs(pairs: &mut Vec<(String, String)>, place: &Place) {
    pairs.push(("name".into(), place.name.clone()));
    pairs.push(("description".into(), place.description.clone()));
    pairs.push(("ambience".into(), place.ambience.clone()));
    pairs.push(("ambience_gain".into(), place.ambience_gain.clone()));
    write_triggers(pairs, "ambience.trigger", &place.ambience_triggers);
    pairs.push(("music".into(), place.music.clone()));
    pairs.push(("music_gain".into(), place.music_gain.clone()));
    pairs.push(("surface".into(), place.surface.clone()));
    pairs.push(("climate".into(), place.climate.clone()));
    pairs.push(("environment".into(), place.environment.clone()));
    for (index, layer) in place.layers.iter().enumerate() {
        pairs.push((format!("layer.{index}.file"), layer.file.clone()));
        pairs.push((format!("layer.{index}.gain"), layer.gain.clone()));
        write_triggers(pairs, &format!("layer.{index}.trigger"), &layer.triggers);
    }
    for (index, beat) in place.clock.iter().enumerate() {
        pairs.push((format!("clock.{index}.after"), beat.after_round.clone()));
        pairs.push((format!("clock.{index}.verb"), beat.verb.clone()));
        pairs.push((format!("clock.{index}.encounter"), beat.encounter.clone()));
        pairs.push((format!("clock.{index}.text"), beat.text.clone()));
        pairs.push((format!("clock.{index}.climate"), beat.climate.clone()));
        pairs.push((format!("clock.{index}.stinger"), beat.stinger.clone()));
        pairs.push((format!("clock.{index}.chance"), beat.chance.clone()));
        pairs.push((format!("clock.{index}.miss_text"), beat.miss_text.clone()));
        pairs.push((format!("clock.{index}.status"), beat.status.clone()));
        pairs.push((format!("clock.{index}.rounds"), beat.rounds.clone()));
        pairs.push((format!("clock.{index}.event"), beat.event.clone()));
        pairs.push((format!("clock.{index}.ability"), beat.ability.clone()));
    }
    for exit in &place.exits {
        let door = place.doors.iter().find(|door| door.to == *exit);
        let empty = Door::default();
        let door = door.unwrap_or(&empty);
        pairs.push((format!("door.{exit}.locked"), bool_text(door.locked)));
        pairs.push((format!("door.{exit}.template_id"), door.template_id.clone()));
        pairs.push((format!("door.{exit}.opens"), door.opens_with.clone()));
        pairs.push((
            format!("door.{exit}.feature"),
            door.opens_with_feature.clone(),
        ));
        pairs.push((format!("door.{exit}.fact"), door.requires_fact.clone()));
        pairs.push((format!("door.{exit}.hint"), door.hint.clone()));
        pairs.push((format!("door.{exit}.force"), bool_text(door.force)));
        pairs.push((format!("door.{exit}.force.label"), door.force_label.clone()));
        pairs.push((
            format!("door.{exit}.force.ability"),
            door.force_ability.clone(),
        ));
        pairs.push((format!("door.{exit}.force.tag"), door.force_tag.clone()));
        pairs.push((format!("door.{exit}.force.dc"), door.force_dc.clone()));
        pairs.push((
            format!("door.{exit}.force.partial"),
            door.force_partial.clone(),
        ));
        pairs.push((
            format!("door.{exit}.force.cost_ability"),
            door.force_cost_ability.clone(),
        ));
        pairs.push((format!("door.{exit}.force.cost"), door.force_cost.clone()));
        pairs.push((format!("door.{exit}.force.fail"), door.force_fail.clone()));
        pairs.push((
            format!("door.{exit}.force.partial_line"),
            door.force_partial_line.clone(),
        ));
        pairs.push((
            format!("door.{exit}.force.success"),
            door.force_success.clone(),
        ));
        pairs.push((
            format!("door.{exit}.force.partial_damage"),
            door.force_partial_damage.clone(),
        ));
        pairs.push((
            format!("door.{exit}.force.fail_damage"),
            door.force_fail_damage.clone(),
        ));
    }
}

fn feature_pairs(pairs: &mut Vec<(String, String)>, feature: &Feature) {
    pairs.push(("name".into(), feature.name.clone()));
    pairs.push(("text".into(), feature.text.clone()));
    pairs.push(("words".into(), feature.words.clone()));
    pairs.push(("hidden".into(), bool_text(feature.hidden)));
    pairs.push(("ability".into(), feature.check.ability.clone()));
    pairs.push(("tag".into(), feature.check.tag.clone()));
    pairs.push(("dc".into(), feature.check.dc.clone()));
    pairs.push(("partial".into(), feature.check.partial.clone()));
    pairs.push(("prose.fail".into(), feature.prose.fail.clone()));
    pairs.push(("prose.partial".into(), feature.prose.partial.clone()));
    pairs.push(("prose.open".into(), feature.prose.open.clone()));
    pairs.push(("requires_item".into(), feature.requires_item.clone()));
    pairs.push(("blocked_by".into(), feature.blocked_by.clone()));
    pairs.push(("text_unblocked".into(), feature.text_unblocked.clone()));
    pairs.push(("wake_encounter".into(), feature.wake_encounter.clone()));
    sound_pairs(pairs, "fail", &feature.fail_sound);
    sound_pairs(pairs, "partial", &feature.partial_sound);
    sound_pairs(pairs, "open", &feature.open_sound);
}

fn person_pairs(pairs: &mut Vec<(String, String)>, person: &Person) {
    pairs.push(("name".into(), person.name.clone()));
    pairs.push(("template_id".into(), person.template_id.clone()));
    pairs.push(("place".into(), person.place.clone()));
    pairs.push(("portrait".into(), person.portrait.clone()));
    pairs.push(("personality".into(), person.personality.clone()));
    pairs.push(("motivations".into(), person.motivations.clone()));
    pairs.push(("knowledge".into(), person.knowledge.clone()));
    pairs.push(("relationships".into(), person.relationships.clone()));
    pairs.push(("reacts".into(), person.reacts_to.clone()));
    pairs.push(("plea_dc".into(), person.plea_dc.clone()));
    pairs.push(("knife_dc".into(), person.knife_dc.clone()));
    pairs.push(("knife.revealed_by".into(), person.knife.revealed_by.clone()));
    pairs.push(("knife.ask.ability".into(), person.knife.ask_ability.clone()));
    pairs.push(("knife.ask.cost".into(), person.knife.ask_cost.clone()));
    pairs.push((
        "knife.force.ability".into(),
        person.knife.force_ability.clone(),
    ));
    pairs.push(("knife.force.dc".into(), person.knife.force_dc.clone()));
    pairs.push(("knife.force.cost".into(), person.knife.force_cost.clone()));
    pairs.push((
        "knife.force.needs_refusal".into(),
        bool_text(person.knife.force_needs_refusal),
    ));
    let mut keys: Vec<String> = NPC_LINES.iter().map(|key| (*key).to_string()).collect();
    for (key, _) in &person.lines {
        if !keys.iter().any(|row| row == key) {
            keys.push(key.clone());
        }
    }
    for key in keys {
        let text = person
            .lines
            .iter()
            .find(|(row, _)| row == &key)
            .map(|(_, text)| text.clone())
            .unwrap_or_default();
        pairs.push((format!("line.{key}"), text));
    }
    for key in NPC_LINES {
        let sound = person
            .sounds
            .iter()
            .find(|(row, _)| row == key)
            .map(|(_, sound)| sound.clone())
            .unwrap_or_default();
        sound_pairs(pairs, key, &sound);
    }
}

fn item_pairs(pairs: &mut Vec<(String, String)>, item: &Item) {
    pairs.push(("name".into(), item.name.clone()));
    pairs.push(("template_id".into(), item.template_id.clone()));
    pairs.push(("kind".into(), item.kind.clone()));
    pairs.push(("at".into(), item.at.clone()));
    pairs.push(("feature".into(), item.feature.clone()));
    pairs.push(("tucked".into(), bool_text(item.tucked)));
    pairs.push((
        "light".into(),
        if item.light > 0 {
            item.light.to_string()
        } else {
            String::new()
        },
    ));
    pairs.push(("lit".into(), bool_text(item.lit != Some(false))));
    pairs.push(("kindles".into(), bool_text(item.kindles)));
    pairs.push(("found".into(), item.note.clone()));
    pairs.push(("text".into(), item.text.clone()));
    pairs.push(("journal".into(), item.journal.clone()));
    pairs.push(("discovers".into(), item.discovers.clone()));
    pairs.push(("effect".into(), item.effect.clone()));
    pairs.push(("abilities".into(), item.abilities.clone()));
    sound_pairs(pairs, "read", &item.read_sound);
    sound_pairs(pairs, "take", &item.take_sound);
    for (index, clock) in item.clocks.iter().enumerate() {
        pairs.push((
            format!("eclock.{index}.id"),
            clock
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        ));
        pairs.push((
            format!("eclock.{index}.type"),
            clock
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("item")
                .to_string(),
        ));
        pairs.push((
            format!("eclock.{index}.shape"),
            clock
                .get("shape")
                .and_then(|v| v.as_str())
                .unwrap_or("progress")
                .to_string(),
        ));
        pairs.push((
            format!("eclock.{index}.visibility"),
            clock
                .get("visibility")
                .and_then(|v| v.as_str())
                .unwrap_or("hidden")
                .to_string(),
        ));
        pairs.push((
            format!("eclock.{index}.label"),
            clock
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        ));
        let when = clock.get("when");
        pairs.push((
            format!("eclock.{index}.when_kind"),
            when.and_then(|v| v.get("kind"))
                .and_then(|v| v.as_str())
                .unwrap_or("item_use")
                .to_string(),
        ));
        if let Some(obj) = when.and_then(|v| v.as_object()) {
            for (key, value) in obj {
                if key == "kind" {
                    continue;
                }
                let text = match value {
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::String(t) => t.clone(),
                    serde_json::Value::Bool(b) => b.to_string(),
                    _ => String::new(),
                };
                pairs.push((format!("eclock.{index}.when_{key}"), text));
            }
        }
        pairs.push((
            format!("eclock.{index}.maximum"),
            clock
                .get("maximum")
                .map(|v| match v {
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::String(text) => text.clone(),
                    _ => String::new(),
                })
                .unwrap_or_default(),
        ));
        let on_fill = clock.get("on_fill");
        pairs.push((
            format!("eclock.{index}.on_fill_op"),
            on_fill
                .and_then(|v| v.get("op"))
                .and_then(|v| v.as_str())
                .unwrap_or("break_item")
                .to_string(),
        ));
        pairs.push((
            format!("eclock.{index}.on_fill_text"),
            on_fill
                .and_then(|v| v.get("text"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        ));
        pairs.push((
            format!("eclock.{index}.on_fill_stinger"),
            on_fill
                .and_then(|v| v.get("stinger").or_else(|| v.get("sfx")))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        ));
        for key in [
            "climate",
            "encounter",
            "status",
            "rounds",
            "event",
            "ability",
        ] {
            pairs.push((
                format!("eclock.{index}.on_fill_{key}"),
                on_fill
                    .and_then(|v| v.get(key))
                    .map(|v| match v {
                        serde_json::Value::Number(n) => n.to_string(),
                        serde_json::Value::String(text) => text.clone(),
                        _ => String::new(),
                    })
                    .unwrap_or_default(),
            ));
        }
        pairs.push((
            format!("eclock.{index}.chance"),
            on_fill
                .and_then(|v| v.get("chance"))
                .map(|v| match v {
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::String(text) => text.clone(),
                    _ => String::new(),
                })
                .unwrap_or_default(),
        ));
        pairs.push((
            format!("eclock.{index}.miss_text"),
            on_fill
                .and_then(|v| v.get("miss_text"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        ));
    }
}

fn sound_pairs(pairs: &mut Vec<(String, String)>, key: &str, sound: &Sound) {
    pairs.push((format!("sound.{key}"), sound.file.clone()));
    pairs.push((format!("gain.{key}"), sound.gain.clone()));
}

fn fresh_id(existing: &[String], prefix: &str) -> String {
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

fn empty_chapters() -> Vec<Chapter> {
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

fn with_entries(mut chapters: Vec<Chapter>, placed: &[(&str, Entry)]) -> Vec<Chapter> {
    for (chapter_id, entry) in placed {
        if let Some(chapter) = chapters.iter_mut().find(|c| c.id == *chapter_id) {
            chapter.entries.push(entry.clone());
        }
    }
    chapters
}

const DESK_PANEL_W: f32 = 440.0;
const GM_PANEL_W: f32 = 360.0;

/// Scenarios the shop sells that are not on this machine until bought.
pub fn shop_offer_scenarios() -> Vec<Scenario> {
    vec![vestry_lamp()]
}

pub fn shop_offer_scenario(id: &str) -> Option<Scenario> {
    shop_offer_scenarios()
        .into_iter()
        .find(|scene| scene.id == id)
}

fn vestry_lamp() -> Scenario {
    Scenario {
        source_yaml: String::new(),
        id: "vestry-lamp".into(),
        title: "Vestry Lamp".into(),
        ruleset: "ember-lite".into(),
        file: String::new(),
        description: "A sealed letter lies in the vestry, known to one person.".into(),
        setup: String::new(),
        voice: String::new(),
        credit: Credits::developed_by_enedi(),
        built_in: false,
        art: String::new(),
        starting: "vestry".into(),
        ending: String::new(),
        places: vec![Place {
            id: "vestry".into(),
            name: "Vestry".into(),
            description: "A quiet room off the nave. The letter is sealed in the desk.".into(),
            ..Default::default()
        }],
        people: vec![Person {
            id: "keeper".into(),
            name: "The keeper".into(),
            personality: "Knows the letter is there, and who it is for.".into(),
            place: "vestry".into(),
            ..Default::default()
        }],
        items: vec![Item {
            id: "sealed-letter".into(),
            name: "Sealed letter".into(),
            at: "vestry".into(),
            kind: "clue".into(),
            note: "The seal is unbroken.".into(),
            ..Default::default()
        }],
        facts: vec![Fact {
            id: "letter-seal".into(),
            text: "The seal is unbroken. Only the keeper knows who it names.".into(),
            gm_only: true,
            ..Default::default()
        }],
        aims: vec![Aim {
            name: "Learn who the letter names".into(),
            description: "Without opening it in front of the wrong person.".into(),
            when: "start".into(),
            ..Default::default()
        }],
        threats: Vec::new(),
        sheets: Vec::new(),
    }
}

fn card_struggle() -> Book {
    Book {
        id: "card-struggle".into(),
        name: "Card struggle".into(),
        family: "Written".into(),
        says: "Icons on cards, spent in a struggle.".into(),
        art: String::new(),
        credit: Credits::enedi(),
        runs: false,
        chapters: with_entries(
            empty_chapters(),
            &[(
                "scene",
                Entry {
                    id: "cards".into(),
                    kind: "card".into(),
                    title: "A card".into(),
                    text: "A card carries icons. A struggle spends them. The engine does not roll this yet.".into(),
                    runs: false,
                    locked: false,
                    details: EntryFields::default(),
                },
            )],
        ),
        screens: Screens::default(),
        component_catalog: Vec::new(),
        revision: String::new(),
        flags: Default::default(),
        built_in: false,
        mechanics: Default::default(),
        wait_lines: Default::default(),
        ruling_custom: false,
        ruling_sections: Vec::new(),
        kernels: None,
        runtime_status: "book_only".into(),
        kit: RulesKit::default(),
        world: serde_json::json!({}),
        characters: Vec::new(),
        forked_from: String::new(),
        character_library: serde_json::Value::Null,
        character: serde_json::Value::Null,
        procedures_origin: String::new(),
        procedures_revision: String::new(),
        procedures_intent: String::new(),
        advice: Vec::new(),
    }
}

const AUDIO_EXT: &[&str] = &["ogg", "mp3", "wav", "m4a", "aac", "flac", "webm"];
const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];
const DOC_EXT: &[&str] = &["pdf", "txt", "md", "html", "png", "jpg", "jpeg", "webp"];
const ANY_EXT: &[&str] = &[
    "ogg", "mp3", "wav", "m4a", "aac", "flac", "webm", "png", "jpg", "jpeg", "webp", "gif", "pdf",
    "txt", "md", "html",
];

fn asset_dialog(kind: AssetKind) -> (&'static str, &'static str, &'static [&'static str]) {
    match kind {
        AssetKind::Sfx | AssetKind::Music | AssetKind::Amb => ("Add audio", "Audio", AUDIO_EXT),
        AssetKind::Art | AssetKind::Portraits | AssetKind::Locations | AssetKind::Icons => {
            ("Add a picture", "Image", IMAGE_EXT)
        }
        AssetKind::Docs => ("Add a document", "Document", DOC_EXT),
        AssetKind::Shelf => ("Add an asset", "Asset", ANY_EXT),
    }
}

fn shelf_of(path: &std::path::Path) -> AssetKind {
    let ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if AUDIO_EXT.contains(&ext.as_str()) {
        AssetKind::Amb
    } else if IMAGE_EXT.contains(&ext.as_str()) {
        AssetKind::Art
    } else {
        AssetKind::Docs
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_by_picks_a_scenario_item_and_keeps_a_missing_one_visible() {
        let mut studio = Studio::sample();
        studio.scenario = Some("minster-requiem".into());
        studio.select_feature("the-dock", "barrel");
        assert_eq!(
            studio.drafts.get("blocked_by").map(|e| e.text.as_str()),
            Some("lantern")
        );
        let choices = studio.item_id_choices("lantern");
        assert_eq!(choices[0], ("".to_string(), "None".to_string()));
        assert!(
            choices
                .iter()
                .any(|(id, label)| id == "lantern" && label.contains("Dock Lantern"))
        );
        assert!(!choices.iter().any(|(_, label)| label.contains("missing")));

        studio.set_draft("blocked_by", "crowbar");
        studio.commit_selection();
        let barrel = |s: &Studio| {
            s.open_scenario()
                .unwrap()
                .places
                .iter()
                .find(|p| p.id == "the-dock")
                .unwrap()
                .features
                .iter()
                .find(|f| f.id == "barrel")
                .unwrap()
                .blocked_by
                .clone()
        };
        assert_eq!(barrel(&studio), "crowbar");

        let ghost = studio.item_id_choices("ghost-lamp");
        assert!(
            ghost
                .iter()
                .any(|(id, label)| id == "ghost-lamp" && label == "ghost-lamp (missing item)")
        );
        studio.set_draft("blocked_by", "");
        studio.commit_selection();
        assert_eq!(barrel(&studio), "");
    }

    #[test]
    fn a_light_source_item_gets_a_starts_lit_toggle_that_saves_lit_false() {
        let mut studio = Studio::sample();
        studio.scenario = Some("minster-requiem".into());
        studio.select_item("lantern");
        assert_eq!(
            studio.drafts.get("light").map(|e| e.text.as_str()),
            Some("2")
        );
        assert_eq!(
            studio.drafts.get("lit").map(|e| e.text.as_str()),
            Some("true")
        );
        assert_eq!(studio.selected_item_light(), 2);
        let lantern = |s: &Studio| {
            s.open_scenario()
                .unwrap()
                .items
                .iter()
                .find(|i| i.id == "lantern")
                .unwrap()
                .clone()
        };
        studio.set_draft("lit", "false");
        studio.commit_selection();
        assert_eq!(lantern(&studio).lit, Some(false));
        assert_eq!(
            serde_json::to_value(lantern(&studio)).unwrap()["lit"],
            serde_json::json!(false)
        );
        studio.set_draft("lit", "true");
        studio.commit_selection();
        assert_eq!(lantern(&studio).lit, None);
        let row = serde_json::to_value(lantern(&studio)).unwrap();
        assert!(row.get("lit").is_none());
        assert_eq!(row["light"], serde_json::json!(2));

        studio.select_item("crowbar");
        assert_eq!(studio.selected_item_light(), 0);
    }

    #[test]
    fn the_matchbook_kindles_and_the_toggle_saves_it() {
        let mut studio = Studio::sample();
        studio.scenario = Some("minster-requiem".into());
        studio.select_item("inn-matchbook");
        assert_eq!(
            studio.drafts.get("kindles").map(|e| e.text.as_str()),
            Some("true")
        );
        let matchbook = |s: &Studio| {
            s.open_scenario()
                .unwrap()
                .items
                .iter()
                .find(|i| i.id == "inn-matchbook")
                .unwrap()
                .clone()
        };
        studio.set_draft("kindles", "false");
        studio.commit_selection();
        assert!(!matchbook(&studio).kindles);
        assert!(
            serde_json::to_value(matchbook(&studio))
                .unwrap()
                .get("kindles")
                .is_none()
        );
        studio.set_draft("kindles", "true");
        studio.commit_selection();
        assert_eq!(
            serde_json::to_value(matchbook(&studio)).unwrap()["kindles"],
            serde_json::json!(true)
        );
    }

    #[test]
    fn credit_from_fork_keeps_designer_and_seeds_account() {
        let source = Credits::dicebound();
        let forked = Credits::from_fork(&source, "Ada");
        assert_eq!(forked.designer, source.designer);
        assert_eq!(forked.publisher, source.publisher);
        assert_eq!(forked.author, "Ada");
        assert_eq!(forked.developer, "Ada");
        let owned = Credits::owned_by("Ada");
        assert!(owned.designer.is_empty());
        assert_eq!(owned.author, "Ada");
        assert_eq!(owned.developer, "Ada");
    }

    #[test]
    fn stats_section_index_and_replay_flag_gate() {
        assert_eq!(Section::from_index(6), Section::Stats);
        assert_eq!(Section::Stats.index(), 6);
        let mut studio = Studio::sample();
        studio.stats_n_det = 2;
        studio.stats_n_live = 2;
        studio.stats_use_llm = false;
        studio.select_stats_overview();
        assert_eq!(studio.section, Section::Stats);
        assert!(matches!(studio.selection, Selection::StatsOverview));
    }

    #[test]
    fn stats_focus_and_board_inspector_chrome() {
        let mut studio = Studio::sample();
        studio.surface = Surface::Board;
        studio.inspector.set_open(true);
        studio.select_stats_overview();
        assert!(!studio.shows_board_inspector());
        assert!(!studio.inspector.is_open());
        studio.focus_stats_campaign("camp-1");
        assert_eq!(studio.stats_focus_campaign.as_deref(), Some("camp-1"));
        assert!(matches!(studio.selection, Selection::StatsOverview));
        studio.focus_stats_campaign("camp-1");
        assert!(studio.stats_focus_campaign.is_none());
        studio.select_playthrough("camp-2");
        assert!(matches!(
            studio.selection,
            Selection::Playthrough(ref id) if id == "camp-2"
        ));
        assert!(!studio.shows_board_inspector());
        studio.set_section(Section::Locations.index());
        assert!(studio.shows_board_inspector());
        assert!(studio.inspector.is_open());
    }

    #[test]
    fn duplicate_ruleset_unlocks_and_retains_designer() {
        let mut studio = Studio::sample();
        studio.account.name = "Ada".into();
        let source = studio
            .books
            .iter()
            .find(|book| book.built_in)
            .cloned()
            .expect("built-in book");
        let source_id = source.id.clone();
        let designer = source.credit.designer.clone();
        studio.duplicate_ruleset(&source_id);
        let copy = studio.open_book_doc().expect("copy open");
        assert!(!copy.built_in);
        assert!(studio.book_editable());
        assert_eq!(copy.credit.designer, designer);
        assert_eq!(copy.credit.author, "Ada");
        assert_ne!(copy.id, source_id);
        assert!(copy.name.contains("copy"));
    }

    #[test]
    fn duplicate_scenario_unlocks_and_retains_designer() {
        let mut studio = Studio::sample();
        studio.account.name = "Ada".into();
        let Some(source_id) = studio.scenarios.first().map(|scene| scene.id.clone()) else {
            return;
        };
        studio.scenarios[0].built_in = true;
        studio.scenarios[0].credit.designer = "Original Designer".into();
        studio.duplicate_scenario(&source_id);
        let copy = studio.open_scenario().expect("copy open");
        assert!(!copy.built_in);
        assert!(studio.scenario_editable());
        assert_eq!(copy.credit.designer, "Original Designer");
        assert_eq!(copy.credit.author, "Ada");
        assert_ne!(copy.id, source_id);
    }

    #[test]
    fn engine_draft_validates_and_previews_without_changing_the_book() {
        let mut studio = Studio::sample();
        studio.draft_name = TextEdit::new("Studio Engine Preview Fixture");
        studio.write_ruleset();
        studio.show_engine();
        assert!(studio.can_start_engine());
        studio.start_engine();
        assert!(studio.engine_draft().unwrap().dirty());
        studio.engine_edit().select("strike");
        studio.engine_edit().face.set_value(Some(10.0));
        studio.preview_engine();
        let preview = studio.engine_draft().unwrap().preview.as_ref().unwrap();
        assert_eq!(preview.roll, Some(10));
        assert_eq!(preview.hit, Some(true));
        assert_eq!(preview.before["player"]["effort"], 2);
        assert_eq!(preview.balances["player"]["effort"], 1);
        assert_eq!(preview.balances["sample_target"]["guard"], 3);
        assert!(studio.open_book_doc().unwrap().kernels.is_none());

        studio.engine_edit().resources[0]
            .maximum
            .set_value(Some(1.0));
        studio.check();
        assert!(
            studio
                .engine_draft()
                .unwrap()
                .note
                .contains("resources[0].initial")
        );
        studio.preview_engine();
        assert!(studio.engine_draft().unwrap().preview.is_none());

        studio.show_screens();
        assert!(studio.screens && !studio.engine);
        studio.show_engine();
        assert!(studio.engine && !studio.screens);
        assert!(studio.engine_draft().unwrap().dirty());
        studio.discard_engine();
        assert!(studio.engine_draft().is_none());
    }

    #[test]
    fn a_die_kind_pattern_is_chosen_from_the_known_engravings() {
        let mut studio = Studio::sample();
        let mut book = card_struggle();
        book.mechanics.insert(
            "die_kinds".into(),
            serde_json::json!({"pool": {"sides": 4, "fill": "#E8DCC8", "pattern": "solid"}}),
        );
        studio.books.push(book);
        studio.open_rules_book("card-struggle");
        let pattern = |s: &Studio| {
            s.books
                .iter()
                .find(|b| b.id == "card-struggle")
                .and_then(|b| b.mechanics.get("die_kinds"))
                .and_then(|k| k.pointer("/pool/pattern"))
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        };
        assert_eq!(pattern(&studio).as_deref(), Some("solid"));
        studio.set_die_kind_pattern("pool", crate::dice::Pattern::Obsidian);
        assert_eq!(pattern(&studio).as_deref(), Some("obsidian"));
        // A typed word that isn't an engraving is refused rather than stored.
        studio.rules_value_drafts.insert(
            (false, "die_kinds.pool.pattern".into()),
            TextEdit::new("sparkles"),
        );
        studio.write_die_kind_field("pool", "pattern");
        assert_eq!(pattern(&studio).as_deref(), Some("obsidian"));
    }

    #[test]
    fn engine_discard_restores_saved_order_and_blocks_referenced_resource_removal() {
        let mut studio = Studio::sample();
        let spec = studio.engine_template_named(KernelSpec::HOST).unwrap();
        let mut book = card_struggle();
        book.kernels = Some(serde_json::to_value(&spec).unwrap());
        studio.books.push(book);
        studio.open_rules_book("card-struggle");
        studio.show_engine();
        let draft = studio.engine_edit();
        assert!(!draft.dirty());
        draft.remove_resource(0);
        assert_eq!(draft.resources.len(), 2);
        assert!(draft.note.contains("uses effort"));
        draft.add_resource();
        draft.resources.swap(0, 2);
        draft.add_action();
        draft.remove_action(1);
        let EngineSpec::Pool(edited) =
            crate::catalog::check_kernel(&draft.spec().unwrap()).unwrap()
        else {
            panic!("expected pool draft")
        };
        assert_eq!(edited.resources[0].id, "resource_1");
        assert_eq!(edited.actions[1].id, "action_1");
        studio.discard_engine();
        let draft = studio.engine_draft().unwrap();
        assert_eq!(draft.spec().unwrap(), spec);
        assert!(!draft.dirty());
    }

    #[test]
    fn quorum_draft_round_trips_order_cost_discounts_and_predicates() {
        let mut studio = Studio::sample();
        let template = studio.kernel_catalog.templates[EngineSpec::QUORUM].clone();
        assert!(
            template["protocol"]["moves"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["op"].is_string())
        );
        studio.open_rules_book("quorum");
        studio.show_engine();
        assert!(studio.engine_draft().is_none());
        assert!(!studio.can_start_engine_named(EngineSpec::QUORUM));

        let mut book = card_struggle();
        book.kernels = Some(template.clone());
        studio.books.push(book);
        studio.open_rules_book("card-struggle");
        studio.show_engine();
        let draft = studio.engine_edit();
        assert!(!draft.dirty());
        assert_eq!(
            serde_json::to_value(draft.spec().unwrap()).unwrap(),
            template
        );

        let quorum = draft.quorum.as_mut().unwrap();
        let propose = quorum
            .moves
            .iter()
            .position(|row| row.id == "propose")
            .unwrap();
        quorum.moves.rotate_left(propose);
        quorum.moves[0].attention.set_value(Some(3.0));
        quorum.moves[0]
            .discounts
            .as_mut()
            .unwrap()
            .insert("scout".into(), number_edit(2));
        quorum.min_seals = Some(number_edit(1));
        quorum.max_open_challenges = Some(number_edit(0));
        quorum.ticks_lte = number_edit(2);
        quorum.drift_gte = number_edit(2);
        draft.changed();
        assert!(draft.dirty());
        let spec = draft.spec().unwrap();
        assert_eq!(crate::catalog::check_kernel(&spec).unwrap(), spec);
        let edited = serde_json::to_value(spec).unwrap();
        assert_eq!(
            edited["protocol"]["moves"][0],
            serde_json::json!({
                "id": "propose", "cost": {"Attention": 3}, "discounts": {"composer": 1, "scout": 2},
                "op": "insert_warrant",
            })
        );
        assert_eq!(
            edited["protocol"]["win"],
            serde_json::json!({"min_seals": 1, "max_open_challenges": 0})
        );
        assert_eq!(
            edited["protocol"]["lose"],
            serde_json::json!({"ticks_lte": 2, "drift_gte": 2})
        );

        draft.select("propose");
        draft.quorum.as_mut().unwrap().sample_role = "scout".into();
        studio.preview_engine();
        let draft = studio.engine_edit();
        let preview = draft
            .quorum
            .as_ref()
            .unwrap()
            .preview
            .as_ref()
            .unwrap_or_else(|| panic!("{}", draft.note));
        assert_eq!(preview.before.attention - preview.after.attention, 1);
        assert_eq!(preview.before.ticks - preview.after.ticks, 1);
        assert!(preview.blocked.is_none());
        assert_eq!(
            studio.open_book_doc().unwrap().kernels.as_ref(),
            Some(&template)
        );

        studio.engine_edit().select("seal");
        studio.preview_engine();
        let draft = studio.engine_edit();
        let preview = draft.quorum.as_ref().unwrap().preview.as_ref().unwrap();
        assert_eq!(preview.after.status, "won");
        assert_eq!(preview.after.seals, 1);

        let draft = studio.engine_edit();
        draft.quorum.as_mut().unwrap().moves[0]
            .attention
            .set_value(Some(1.0));
        studio.check();
        assert!(
            studio
                .engine_draft()
                .unwrap()
                .note
                .contains("discounts.scout")
        );
        studio.discard_engine();
        let draft = studio.engine_draft().unwrap();
        assert_eq!(
            serde_json::to_value(draft.spec().unwrap()).unwrap(),
            template
        );
        assert!(!draft.dirty());

        let mut unsupported = template;
        unsupported["protocol"]["win"]["future"] = true.into();
        assert!(serde_json::from_value::<EngineSpec>(unsupported).is_err());
    }

    #[test]
    fn quorum_draft_keeps_a_renamed_move_and_its_operation() {
        let mut studio = Studio::sample();
        let mut renamed = studio.kernel_catalog.templates[EngineSpec::QUORUM].clone();
        for row in renamed["protocol"]["moves"].as_array_mut().unwrap() {
            if row["id"] == "propose" {
                row["id"] = "lodge".into();
            }
        }
        let spec: EngineSpec = serde_json::from_value(renamed.clone()).unwrap();
        assert!(spec.supported(&studio.kernel_catalog));
        let mut book = card_struggle();
        book.kernels = Some(renamed);
        studio.books.push(book);
        studio.open_rules_book("card-struggle");
        studio.show_engine();
        let kept = serde_json::to_value(studio.engine_draft().unwrap().spec().unwrap()).unwrap();
        assert_eq!(kept["protocol"]["moves"][3]["id"], "lodge");
        assert_eq!(kept["protocol"]["moves"][3]["op"], "insert_warrant");
    }

    #[test]
    fn quorum_draft_renames_a_move_and_keeps_its_operation() {
        let mut studio = Studio::sample();
        let template = studio.kernel_catalog.templates[EngineSpec::QUORUM].clone();
        let mut book = card_struggle();
        book.kernels = Some(template);
        studio.books.push(book);
        studio.open_rules_book("card-struggle");
        studio.show_engine();
        studio.engine_edit().select("propose");
        studio
            .engine_edit()
            .quorum
            .as_mut()
            .unwrap()
            .moves
            .iter_mut()
            .find(|row| row.id == "propose")
            .unwrap()
            .id_edit = rune::TextEdit::new("lodge");
        let draft = studio.engine_edit();
        let mut action = draft.action.clone();
        let index = draft
            .quorum
            .as_ref()
            .unwrap()
            .moves
            .iter()
            .position(|row| row.id == "propose")
            .unwrap();
        draft
            .quorum
            .as_mut()
            .unwrap()
            .rename_move(index, &mut action)
            .unwrap();
        draft.action = action;
        let kept = serde_json::to_value(draft.spec().unwrap()).unwrap();
        let lodge = kept["protocol"]["moves"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "lodge")
            .unwrap();
        assert_eq!(lodge["op"], "insert_warrant");
        assert!(
            kept["protocol"]["moves"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["op"].is_string())
        );
        studio.engine_edit().select("lodge");
        studio.preview_engine();
        let draft = studio.engine_edit();
        let preview = draft
            .quorum
            .as_ref()
            .unwrap()
            .preview
            .as_ref()
            .unwrap_or_else(|| panic!("{}", draft.note));
        assert!(preview.blocked.is_none());

        let draft = studio.engine_edit();
        draft
            .quorum
            .as_mut()
            .unwrap()
            .moves
            .iter_mut()
            .find(|row| row.id == "lodge")
            .unwrap()
            .id_edit = rune::TextEdit::new("Lodge Move");
        let mut action = draft.action.clone();
        let index = draft
            .quorum
            .as_ref()
            .unwrap()
            .moves
            .iter()
            .position(|row| row.id == "lodge")
            .unwrap();
        let refused = draft
            .quorum
            .as_mut()
            .unwrap()
            .rename_move(index, &mut action)
            .unwrap_err();
        assert!(refused.contains("short lowercase key"));
        assert_eq!(
            draft
                .quorum
                .as_ref()
                .unwrap()
                .moves
                .iter()
                .find(|row| row.id == "lodge")
                .unwrap()
                .id,
            "lodge"
        );
        assert!(draft.spec().unwrap_err().contains("Lodge Move"));
    }

    #[test]
    fn card_starter_round_trips_and_previews_new_outcomes() {
        let mut studio = Studio::sample();
        let template = studio.kernel_catalog.templates[KernelSpec::CARD_TEMPLATE].clone();
        let mut book = card_struggle();
        book.kernels = Some(template.clone());
        studio.books.push(book);
        studio.open_rules_book("card-struggle");
        studio.show_engine();
        let draft = studio.engine_edit();
        assert!(!draft.dirty());
        assert_eq!(
            serde_json::to_value(draft.spec().unwrap()).unwrap(),
            template
        );

        draft.remove_track(1);
        assert!(draft.note.contains("survey uses alarm"));
        draft.select("survey");
        draft.face.set_value(Some(2.0));
        studio.preview_engine();
        let draft = studio.engine_edit();
        let preview = draft.preview.as_ref().unwrap();
        assert_eq!(preview.roll, Some(2));
        assert_eq!(preview.hit, None);
        assert_eq!(preview.outcome.as_ref().unwrap().label, "Setback");
        assert_eq!(preview.before_tracks["player"]["alarm"], 0);
        assert_eq!(preview.tracks["player"]["alarm"], 2);

        draft.select("interpret");
        studio.preview_engine();
        let draft = studio.engine_edit();
        let preview = draft.preview.as_ref().unwrap();
        assert_eq!(preview.roll, None);
        assert_eq!(preview.outcome.as_ref().unwrap().label, "Win");
        assert_eq!(preview.struggle.as_ref().unwrap().strength, 2);
        assert_eq!(preview.before_hands["player"], ["lantern_notes"]);
        assert!(preview.hands["player"].is_empty());
        assert_eq!(preview.hands["sample_target"], ["tangled_mark"]);

        draft.struggle.as_mut().unwrap().opposition_hand = Some(vec![]);
        let empty = serde_json::to_value(draft.spec().unwrap()).unwrap();
        assert_eq!(
            empty["card_struggle"]["opposition_hand"],
            serde_json::json!([])
        );
        draft.struggle.as_mut().unwrap().opposition_hand = None;
        let mirrored = serde_json::to_value(draft.spec().unwrap()).unwrap();
        assert!(mirrored["card_struggle"].get("opposition_hand").is_none());
        studio.discard_engine();
        assert_eq!(
            serde_json::to_value(studio.engine_edit().spec().unwrap()).unwrap(),
            template
        );
    }

    #[test]
    fn typed_draft_can_add_extensions_without_a_card_template() {
        let studio = Studio::sample();
        let base = studio.engine_template_named(KernelSpec::HOST).unwrap();
        let mut draft = EngineDraft::new(base, true);
        draft.add_track("clock");
        draft.use_outcome_table(0);
        draft.add_band(0);
        let bands = draft.actions[0]
            .roll
            .as_mut()
            .unwrap()
            .outcomes
            .as_mut()
            .unwrap();
        assert_eq!(bands.len(), 2);
        bands[1].effect = DraftEffect::adjust_track("clock_1".into());
        draft.enable_struggle("scroll");
        let play = &mut draft.struggle.as_mut().unwrap().cards[0].plays[0];
        play.effects[0] = DraftEffect::adjust_track("clock_1".into());
        let EngineSpec::Pool(checked) =
            crate::catalog::check_kernel(&draft.spec().unwrap()).unwrap()
        else {
            panic!("expected pool draft")
        };
        assert!(checked.actions[0].hit.is_none());
        assert_eq!(checked.tracks.unwrap()[0].kind, "clock");
        assert_eq!(checked.card_struggle.unwrap().hand, ["card_1"]);
        let mut unknown = serde_json::to_value(draft.spec().unwrap()).unwrap();
        unknown["actions"][0]["roll"]["future"] = true.into();
        assert!(serde_json::from_value::<KernelSpec>(unknown).is_err());
    }

    #[test]
    fn card_only_draft_allows_empty_resources_and_actions() {
        let studio = Studio::sample();
        let base = studio
            .engine_template_named(KernelSpec::CARD_TEMPLATE)
            .unwrap();
        let mut draft = EngineDraft::new(base, true);
        for _ in 0..draft.actions.len() {
            draft.remove_action(0);
        }
        for play in &mut draft.struggle.as_mut().unwrap().cards[0].plays {
            play.costs.clear();
        }
        for _ in 0..draft.resources.len() {
            draft.remove_resource(0);
        }
        draft.remove_play(0, 1);
        draft.remove_play(0, 0); // The only remaining action must stay.
        let EngineSpec::Pool(spec) = crate::catalog::check_kernel(&draft.spec().unwrap()).unwrap()
        else {
            panic!("expected pool draft")
        };
        assert!(spec.actions.is_empty() && spec.resources.is_empty());
        assert_eq!(draft.action, "interpret");
        assert_eq!(spec.card_struggle.unwrap().cards[0].plays.len(), 1);
    }

    use super::*;

    #[test]
    fn muted_table_consumes_cues_and_distinguishes_repeated_sounds() {
        let mut studio = Studio::sample();
        studio.toggle_scene_mute();
        let cue = serde_json::json!({"meta":{"sfx":"bell.wav"}});
        let mut state = serde_json::json!({"campaign_id":"dicebound","transcript":[cue]});
        studio.sync_sfx(&state);
        let first = studio.scene_sfx.clone();
        assert!(!first.is_empty());
        assert!(studio.scene_shot_source.is_empty());
        state["transcript"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"meta":{"sfx":"bell.wav"}}));
        studio.sync_sfx(&state);
        assert_ne!(studio.scene_sfx, first);
        assert!(studio.scene_shot_source.is_empty());
    }

    #[test]
    fn theater_prefers_outcome_band_cues_over_transcript() {
        let mut studio = Studio::sample();
        let state = serde_json::json!({
            "campaign_id": "dicebound",
            "last_theater": {
                "event_id": "gate-1",
                "outcome": "partial",
                "band_sfx": {
                    "success": "win.wav",
                    "partial": {"file": "partial.wav", "gain": 0.4},
                    "fail": "lose.wav"
                },
                "sfx": "fallback.wav"
            },
            "transcript": [{"meta": {"sfx": "transcript.wav"}}]
        });
        studio.sync_sfx(&state);
        assert!(studio.scene_sfx.contains("gate-1"));
        assert!(studio.scene_sfx.contains("partial"));
        assert_eq!(studio.scene_shot_source, "partial.wav");
        studio.sync_sfx(&state);
        assert_eq!(studio.scene_shot_source, "partial.wav");
    }

    #[test]
    fn rules_value_drafts_preserve_types_and_report_invalid_input() {
        let mut studio = Studio::sample();
        let id = studio.books[0].id.clone();
        studio.books[0]
            .mechanics
            .insert("prof_divisor".into(), 3.into());
        studio.open_rules_book(&id);
        *studio.edit_rules_value(false, "prof_divisor") = TextEdit::new("4.5");
        assert!(
            studio
                .rules_with_drafts(studio.open_book_doc().unwrap())
                .is_err()
        );
        *studio.edit_rules_value(false, "prof_divisor") = TextEdit::new("4");
        assert_eq!(
            studio
                .rules_with_drafts(studio.open_book_doc().unwrap())
                .unwrap()
                .mechanics["prof_divisor"],
            4
        );
    }

    #[test]
    fn hands_toggle_zeros_hand_slots_so_reload_stays_off() {
        let mut studio = Studio::sample();
        let mut book = studio
            .books
            .iter()
            .find(|book| book.id == "dicebound")
            .cloned()
            .expect("dicebound");
        book.id = "dicebound-hands".into();
        book.built_in = false;
        book.flags.insert("hands".into(), true);
        book.mechanics.insert("hand_slots".into(), 2.into());
        studio.books.push(book);
        let id = "dicebound-hands".to_string();
        studio.open_rules_book(&id);
        studio.toggle_rules_flag("hands");
        let book = studio.open_book_doc().expect("open");
        assert_eq!(book.flags.get("hands"), Some(&false));
        assert_eq!(
            book.mechanics.get("hand_slots").and_then(|v| v.as_i64()),
            Some(0)
        );
        studio.toggle_rules_flag("hands");
        let book = studio.open_book_doc().expect("open");
        assert_eq!(book.flags.get("hands"), Some(&true));
        assert_eq!(
            book.mechanics.get("hand_slots").and_then(|v| v.as_i64()),
            Some(2)
        );
    }

    #[test]
    fn bound_editor_opens_engine_not_table_designer() {
        let mut studio = Studio::sample();
        let id = studio.books[0].id.clone();
        studio.open_rules_book(&id);
        studio.show_screens();
        assert!(studio.screens);
        studio.open_bound_editor("Engine");
        assert!(studio.engine);
        assert!(!studio.screens);
        studio.open_bound_editor("Dice");
        assert!(studio.screens);
        assert!(!studio.engine);
        assert_eq!(
            studio
                .drafts
                .get("@screens.settings_tab")
                .map(|e| e.text.as_str()),
            Some("Dice")
        );
    }

    #[test]
    fn board_reorders_rows_and_keeps_the_starting_place() {
        let mut studio = Studio::sample();
        studio.open_board();
        let start = studio.open_scenario().unwrap().starting.clone();
        let original = studio.open_scenario().unwrap().places.len();
        studio.select_place(&start);
        studio.edit_entity_order(None);
        assert_eq!(studio.open_scenario().unwrap().places.len(), original);
        studio.add_place();
        let added = studio
            .open_scenario()
            .unwrap()
            .places
            .last()
            .unwrap()
            .id
            .clone();
        studio.edit_entity_order(Some(-1));
        assert_eq!(
            studio.open_scenario().unwrap().places[original - 1].id,
            added
        );
        studio.edit_entity_order(None);
        assert_eq!(studio.selection, Selection::None);
        assert_eq!(studio.open_scenario().unwrap().places.len(), original);
    }

    #[test]
    fn a_missing_door_is_refused_and_a_sound_board_names_its_start() {
        let studio = Studio::sample();
        let report = studio.check_report();
        assert!(report.contains("Starting place is The Square"), "{report}");

        let mut broken = Studio::sample();
        broken.open_board();
        broken.connect("the-square", "nowhere");
        let report = broken.check_report();
        assert!(report.contains("nowhere"), "{report}");
    }

    #[test]
    fn a_new_ruleset_is_written_and_does_not_run() {
        let mut studio = Studio::sample();
        studio.draft_name = TextEdit::new("Hollow rites");
        studio.draft_family = "ember".into();
        studio.write_ruleset();
        let book = studio
            .books
            .iter()
            .find(|b| b.id == "hollow-rites")
            .expect("book");
        assert!(!book.runs);
        assert_eq!(book.family, "ember");
        assert!(studio.status.contains("does not roll"));
    }

    #[test]
    fn the_disk_library_is_on_the_shelf() {
        let studio = Studio::sample();
        let ids: Vec<&str> = studio
            .scenarios
            .iter()
            .map(|scene| scene.id.as_str())
            .collect();
        for id in [
            "ember-hollow",
            "signal-accord",
            "the-haunting",
            "minster-requiem",
            "lattice-handshake",
        ] {
            assert!(ids.contains(&id), "{ids:?}");
        }
        let haunting = studio
            .scenarios
            .iter()
            .find(|scene| scene.id == "the-haunting")
            .expect("haunting");
        assert!(haunting.items.iter().any(|item| item.is_gear()));
        assert!(haunting.sheets.len() >= 2);
        assert!(!haunting.threats.is_empty());
        assert!(
            studio
                .books
                .iter()
                .any(|book| book.id == "coc7" && book.runs)
        );
        let dicebound = studio
            .books
            .iter()
            .find(|book| book.id == "dicebound")
            .expect("dicebound");
        assert!(
            dicebound.screens.player.iter().any(|zone| {
                zone.blocks.iter().any(|block| block.id == "hands") || zone.id == "hands"
            }),
            "dicebound should expose a Hands rail"
        );
        let ember = studio
            .books
            .iter()
            .find(|book| book.id == "ember-lite")
            .expect("ember-lite");
        assert!(
            ember
                .screens
                .player
                .iter()
                .any(|zone| { zone.id == "hands" && zone.blocks.is_empty() })
        );
        assert!(studio.books.len() > 3, "{}", studio.books.len());
    }

    #[test]
    fn bed_triggers_round_trip_on_off_and_fade() {
        let mut studio = Studio::sample();
        let file = studio.open_scenario().expect("scenario").file.clone();
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/scenarios")
            .join(&file);
        let before = std::fs::read(&path).expect("scenario file");

        studio.select_place("the-square");
        {
            let place = studio
                .open_scenario_mut()
                .unwrap()
                .places
                .iter_mut()
                .find(|place| place.id == "the-square")
                .unwrap();
            place.clock.push(ClockBeat {
                after_round: "1".into(),
                verb: "note".into(),
                text: "The mist thickens.".into(),
                ..Default::default()
            });
            place.features.push(Feature {
                id: "hearth".into(),
                name: "Hearth".into(),
                ..Default::default()
            });
        }
        studio.select_place("the-square");

        let events = scenario_events(studio.open_scenario().unwrap());
        let clock = events
            .iter()
            .find(|(id, _)| id == "clock:the-square:0")
            .expect("clock event")
            .0
            .clone();
        let exit = events
            .iter()
            .find(|(id, _)| id == "exit:the-square:the-cottage")
            .expect("exit event")
            .0
            .clone();
        let open = events
            .iter()
            .find(|(id, _)| id == "feature:the-square:hearth:open")
            .expect("feature result")
            .0
            .clone();
        assert!(
            events
                .iter()
                .any(|(id, _)| id == "feature:the-square:hearth:fail")
        );
        assert!(
            events
                .iter()
                .any(|(id, _)| id == "feature:the-square:hearth:partial")
        );

        studio.add_layer();
        studio.add_bed_trigger("ambience");
        studio.add_bed_trigger("ambience");
        studio.add_bed_trigger("ambience");
        studio.add_bed_trigger("layer.0");
        studio.add_bed_trigger("layer.0");
        studio.add_bed_trigger("layer.0");

        studio.set_draft("ambience.trigger.0.event", &clock);
        studio.set_draft("ambience.trigger.0.state", "on");
        studio.set_draft("ambience.trigger.0.fade", "in");
        studio.set_draft("ambience.trigger.1.event", &exit);
        studio.set_draft("ambience.trigger.1.state", "off");
        studio.set_draft("ambience.trigger.1.fade", "out");
        studio.set_draft("ambience.trigger.2.event", &open);
        studio.set_draft("ambience.trigger.2.state", "on");
        studio.set_draft("ambience.trigger.2.fade", "instant");

        studio.set_draft("layer.0.trigger.0.event", &exit);
        studio.set_draft("layer.0.trigger.0.state", "off");
        studio.set_draft("layer.0.trigger.0.fade", "instant");
        studio.set_draft("layer.0.trigger.1.event", &clock);
        studio.set_draft("layer.0.trigger.1.state", "on");
        studio.set_draft("layer.0.trigger.1.fade", "out");
        studio.set_draft("layer.0.trigger.2.event", &open);
        studio.set_draft("layer.0.trigger.2.state", "off");
        studio.set_draft("layer.0.trigger.2.fade", "in");

        studio.select_place("the-square");
        let place = studio
            .open_scenario()
            .unwrap()
            .places
            .iter()
            .find(|place| place.id == "the-square")
            .unwrap();
        assert_eq!(
            place.ambience_triggers,
            vec![
                BedTrigger {
                    event: clock.clone(),
                    state: "on".into(),
                    fade: "in".into(),
                },
                BedTrigger {
                    event: exit.clone(),
                    state: "off".into(),
                    fade: "out".into(),
                },
                BedTrigger {
                    event: open.clone(),
                    state: "on".into(),
                    fade: "instant".into(),
                },
            ]
        );
        assert_eq!(
            place.layers[0].triggers,
            vec![
                BedTrigger {
                    event: exit,
                    state: "off".into(),
                    fade: "instant".into(),
                },
                BedTrigger {
                    event: clock,
                    state: "on".into(),
                    fade: "out".into(),
                },
                BedTrigger {
                    event: open,
                    state: "off".into(),
                    fade: "in".into(),
                },
            ]
        );
        assert_eq!(
            studio.drafts.get("ambience.trigger.1.fade").unwrap().text,
            "out"
        );
        assert_eq!(
            studio.drafts.get("layer.0.trigger.0.state").unwrap().text,
            "off"
        );

        studio.save();
        assert!(
            studio.status.starts_with("Not written."),
            "{}",
            studio.status
        );
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn kit_stamp_and_explicit_promote_link_template_id() {
        let mut studio = Studio::sample();
        let ruleset = studio.scenarios[0].ruleset.clone();
        let book = studio
            .books
            .iter_mut()
            .find(|book| book.id == ruleset)
            .expect("scenario ruleset on shelf");
        book.kit.items.insert(
            "torch".into(),
            serde_json::json!({"id": "torch", "name": "Torch", "kind": "tool", "effect": "light"}),
        );
        studio.scenario = Some(studio.scenarios[0].id.clone());
        let before = studio.open_scenario().unwrap().items.len();
        studio.stamp_from_kit("items", "torch");
        let scene = studio.open_scenario().unwrap();
        assert_eq!(scene.items.len(), before + 1);
        let stamped = scene.items.last().unwrap();
        assert_eq!(stamped.template_id, "torch");
        assert_eq!(stamped.name, "Torch");
        assert_eq!(stamped.kind, "tool");
        studio.selection = Selection::Item(stamped.id.clone());
        studio.promote_selection_to_kit();
        let kit = studio.scenario_kit().unwrap();
        assert_eq!(
            kit.items
                .get("torch")
                .and_then(|row| row.get("name"))
                .and_then(|v| v.as_str()),
            Some("Torch")
        );
    }

    #[test]
    fn kit_structured_abilities_promote_and_stamp_round_trip() {
        let mut studio = Studio::sample();
        studio.scenario = Some(studio.scenarios[0].id.clone());
        let ability = serde_json::json!({
            "name": "quick_slash",
            "cost": {"Finesse": 1},
            "effect": {"damage": "1d4", "status": "Bleeding", "status_rounds": 2},
        });
        let abilities_text = serde_json::to_string_pretty(&serde_json::json!([ability])).unwrap();
        let id: String = "field-knife".into();
        {
            let scene = studio.open_scenario_mut().unwrap();
            scene.items.push(Item {
                id: id.clone(),
                name: "Fisher's Knife".into(),
                kind: "weapon".into(),
                abilities: abilities_text,
                ..Default::default()
            });
        }
        studio.selection = Selection::Item(id);
        studio.promote_selection_to_kit();
        let template_id = studio
            .open_scenario()
            .unwrap()
            .items
            .iter()
            .find(|item| item.id == "field-knife")
            .unwrap()
            .template_id
            .clone();
        let kit_row = studio
            .scenario_kit()
            .unwrap()
            .items
            .get(&template_id)
            .expect("promoted kit row");
        let kit_abilities = kit_row.get("abilities").expect("abilities array");
        assert_eq!(
            kit_abilities.as_array().unwrap()[0]
                .get("name")
                .and_then(|v| v.as_str()),
            Some("quick_slash")
        );
        assert_eq!(
            kit_abilities.as_array().unwrap()[0]
                .get("cost")
                .and_then(|v| v.get("Finesse"))
                .and_then(|v| v.as_i64()),
            Some(1)
        );

        studio.stamp_from_kit("items", &template_id);
        let stamped = studio.open_scenario().unwrap().items.last().unwrap();
        let round_trip: Vec<serde_json::Value> =
            serde_json::from_str(&stamped.abilities).expect("abilities json");
        assert_eq!(round_trip[0]["name"], "quick_slash");
        assert_eq!(round_trip[0]["effect"]["damage"], "1d4");
    }

    #[test]
    fn kit_entry_duplicate_and_rename_id() {
        let mut studio = Studio::sample();
        let mut book = card_struggle();
        book.kit.items.insert(
            "torch".into(),
            serde_json::json!({"id": "torch", "name": "Torch"}),
        );
        studio.books.push(book);
        studio.open_rules_book("card-struggle");
        studio.show_kit();
        studio.select_kit_entry("items", "torch");
        studio.duplicate_kit_entry();
        let kit = &studio.open_book_doc().unwrap().kit;
        assert!(kit.items.contains_key("torch-copy"));
        studio.select_kit_entry("items", "torch-copy");
        studio
            .drafts
            .insert("kit-entry-id".into(), TextEdit::new("lantern"));
        studio.rename_kit_entry_id();
        assert!(
            studio
                .open_book_doc()
                .unwrap()
                .kit
                .items
                .contains_key("lantern")
        );
        assert!(
            !studio
                .open_book_doc()
                .unwrap()
                .kit
                .items
                .contains_key("torch-copy")
        );
    }

    #[test]
    fn kit_npc_relationships_json_round_trip() {
        let mut studio = Studio::sample();
        studio.scenario = Some(studio.scenarios[0].id.clone());
        let relationships = serde_json::to_string_pretty(&serde_json::json!([
            {"id": "keeper", "stance": "wary"},
            {"id": "party", "stance": "curious"},
        ]))
        .unwrap();
        let id: String = "mira".into();
        {
            let scene = studio.open_scenario_mut().unwrap();
            scene.people.push(Person {
                id: id.clone(),
                name: "Mira".into(),
                relationships,
                ..Default::default()
            });
        }
        studio.selection = Selection::Person(id);
        studio.promote_selection_to_kit();
        let template_id = studio
            .open_scenario()
            .unwrap()
            .people
            .iter()
            .find(|person| person.id == "mira")
            .unwrap()
            .template_id
            .clone();
        let row = studio
            .scenario_kit()
            .unwrap()
            .npcs
            .get(&template_id)
            .expect("npc kit row");
        assert!(row.get("relationships").unwrap().is_array());

        studio.stamp_from_kit("npcs", &template_id);
        let stamped = studio.open_scenario().unwrap().people.last().unwrap();
        let parsed: Vec<serde_json::Value> =
            serde_json::from_str(&stamped.relationships).expect("relationships json");
        assert_eq!(parsed[0]["stance"], "wary");
    }

    #[test]
    fn kit_custom_kind_fields_and_ability_effect_helpers() {
        let mut studio = Studio::sample();
        let Some(book) = studio.books.iter_mut().find(|book| book.id == "dicebound") else {
            return;
        };
        book.kit.kinds = book.kit.kind_specs();
        book.kit.kinds.push(KitKindSpec {
            id: "spells".into(),
            label: "Spells".into(),
            editor: "generic".into(),
            fields: vec![
                "level".into(),
                "school".into(),
                "summary".into(),
                "notes".into(),
                "art".into(),
            ],
            builtin: false,
        });
        book.kit.tables.insert(
            "spells".into(),
            BTreeMap::from([(
                "fire-bolt".into(),
                serde_json::json!({
                    "id": "fire-bolt",
                    "name": "Fire Bolt",
                    "level": "cantrip",
                    "school": "evocation",
                    "summary": "1d10 fire",
                }),
            )]),
        );
        book.kit.items.insert(
            "knife".into(),
            serde_json::json!({
                "id": "knife",
                "name": "Knife",
                "kind": "weapon",
                "abilities": [{
                    "name": "slash",
                    "cost": {"Finesse": 1},
                    "effect": {"damage": "1d4"},
                }],
            }),
        );
        studio.open_rules_book("dicebound");
        studio.show_kit();
        assert!(studio.open_book_doc().unwrap().kit.has_kind("spells"));
        assert_eq!(
            studio.open_book_doc().unwrap().kit.kind_fields("spells"),
            vec!["level", "school", "summary", "notes", "art"]
        );
        studio.open_kit_kind("spells");
        assert_eq!(studio.kit_kind, "spells");
        studio.select_kit_entry("spells", "fire-bolt");
        studio.load_fields();
        assert_eq!(
            studio.drafts.get("level").map(|e| e.text.as_str()),
            Some("cantrip")
        );

        studio.open_kit_kind("items");
        studio.select_kit_entry("items", "knife");
        studio.load_fields();
        studio.set_kit_ability_field(0, "grant", "coins, dock-lantern");
        studio.set_kit_ability_field(0, "learn", "sigil-true");
        studio.set_kit_ability_field(0, "partial_journal", "A nick.");
        let ability = studio.kit_abilities()[0].clone();
        assert_eq!(
            ability["effect"]["grant"],
            serde_json::json!(["coins", "dock-lantern"])
        );
        assert_eq!(
            ability["effect"]["learn"],
            serde_json::json!(["sigil-true"])
        );
        assert_eq!(ability["partial_effect"]["journal"], "A nick.");

        let binds = card_slot_bind_options(&["level".into(), "school".into()]);
        assert!(binds.iter().any(|(_, bind)| bind == "abilities.1.cost"));
        assert!(binds.iter().any(|(_, bind)| bind == "level"));
    }
}

fn json_str(value: &serde_json::Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|item| item.as_str())
        .unwrap_or("")
        .to_string()
}

fn scene_binding(state: &serde_json::Value) -> bool {
    if crate::chargen::open(state) {
        return true;
    }
    let pool = state
        .get("system")
        .and_then(|system| system.get("pool"))
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    if !pool {
        return false;
    }
    let Some(pc) = state.get("pc") else {
        return false;
    };
    pc.get("vitals_chosen") == Some(&serde_json::Value::Bool(false))
        || pc.get("dice_chosen") == Some(&serde_json::Value::Bool(false))
}

fn scene_layers(loc: &serde_json::Value) -> Vec<(String, f32)> {
    let mut out = Vec::new();
    if let Some(rows) = loc
        .get("ambience_layers")
        .and_then(|value| value.as_array())
    {
        if !rows.is_empty() {
            for row in rows {
                let (file, gain) = match row {
                    serde_json::Value::String(text) => (text.clone(), 0.75),
                    _ => {
                        let file = json_str(row, "file");
                        let url = if file.is_empty() {
                            json_str(row, "url")
                        } else {
                            file
                        };
                        let gain = row
                            .get("gain")
                            .and_then(|value| value.as_f64())
                            .unwrap_or(0.75) as f32;
                        (url, gain)
                    }
                };
                if !file.is_empty() {
                    out.push((file, gain));
                }
            }
            return out;
        }
    }
    let file = json_str(loc, "ambience_file");
    let url = if file.is_empty() {
        json_str(loc, "ambience")
    } else {
        file
    };
    if !url.is_empty() {
        let gain = loc
            .get("ambience_gain")
            .and_then(|value| value.as_f64())
            .unwrap_or(0.82) as f32;
        out.push((url, gain));
    }
    out
}

fn audio_name(source: &str) -> Option<&str> {
    let source = source.trim().trim_start_matches('/');
    let name = source.rsplit('/').next().unwrap_or("").trim();
    let name = name.split('?').next().unwrap_or("").trim();
    if name.is_empty() || name.contains("..") {
        None
    } else {
        Some(name)
    }
}

fn sfx_ref(value: &serde_json::Value) -> (String, f32) {
    match value {
        serde_json::Value::String(text) => (text.clone(), 0.7),
        serde_json::Value::Object(_) => {
            let file = json_str(value, "file");
            let url = if file.is_empty() {
                json_str(value, "url")
            } else {
                file
            };
            let gain = value
                .get("gain")
                .and_then(|item| item.as_f64())
                .unwrap_or(0.7) as f32;
            (url, gain)
        }
        _ => (String::new(), 0.7),
    }
}
