//! Scenario documents the board edits: places, people, items, facts, and aims.

use serde::{Deserialize, Serialize};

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
    /// The rest of the character sheet.
    #[serde(default)]
    pub sheet: CharacterSheet,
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

/// What an author writes of a person beyond the fields every scenario had: the
/// words by field, and the lists of rows by field. The reader names the fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct CharacterSheet {
    pub words: std::collections::BTreeMap<String, String>,
    pub rows: std::collections::BTreeMap<String, Vec<SheetRow>>,
}

/// One row of a list on a character sheet, by field.
pub type SheetRow = std::collections::BTreeMap<String, String>;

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
    /// Weapons, tools and armour are listed on Gear, and every other item on Items.
    pub fn is_gear(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "weapon" | "tool" | "armor" | "improvised"
        )
    }

    /// The kinds an author may choose between, as id and label. Each list keeps to its
    /// own tab, so a choice never takes the item off the tab it is on.
    pub fn kinds(&self) -> &'static [(&'static str, &'static str)] {
        if self.is_gear() {
            &[("weapon", "Weapon"), ("tool", "Tool"), ("armor", "Armor")]
        } else {
            &[
                ("document", "Document"),
                ("clue", "Clue"),
                ("collectable", "Collectable"),
                ("consumable", "Consumable"),
                ("generic", "Generic"),
            ]
        }
    }

    /// What its card on the map is headed with.
    pub fn card_kind(&self) -> &'static str {
        match self.kind.as_str() {
            "weapon" | "improvised" => "Weapon",
            "tool" => "Tool",
            "armor" => "Armor",
            _ => "Item",
        }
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

#[derive(Clone, Debug, Default, Serialize)]
pub struct SheetField {
    pub key: String,
    pub value: String,
    pub long: bool,
    /// `value` is JSON for a number, list or table, not the words themselves.
    pub json: bool,
}

/// A defence the scenario offers while an attack is pending.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Reaction {
    pub id: String,
    pub name: String,
    /// JSON object of dice points, such as `{"Brawn": 1}`.
    pub cost: String,
    pub defence: String,
    pub text: String,
}

fn is_zero_light(value: &i64) -> bool {
    *value == 0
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

impl Sheet {
    pub fn has(&self, key: &str) -> bool {
        self.fields.iter().any(|field| field.key == key)
    }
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
    /// The journal file read beside it.
    #[serde(skip)]
    pub source_journal: Option<String>,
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
    /// The variant of the rules this adventure is played in. Empty for the plain game.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub variant: String,
    /// The modules of the rules this adventure is played with.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modules: Vec<String>,
    pub places: Vec<Place>,
    pub people: Vec<Person>,
    pub items: Vec<Item>,
    pub facts: Vec<Fact>,
    pub aims: Vec<Aim>,
    pub threats: Vec<Threat>,
    pub sheets: Vec<Sheet>,
    pub reactions: Vec<Reaction>,
    /// Rules only this adventure has, in the form the Play pages write.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub play: serde_json::Value,
}
