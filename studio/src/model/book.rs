//! Rules-book documents: chapters, kit, screens, and advice.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::{Credits, DeskFace, EntryFields};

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

pub(crate) fn empty_kit_table() -> &'static BTreeMap<String, serde_json::Value> {
    use std::sync::OnceLock;
    static EMPTY: OnceLock<BTreeMap<String, serde_json::Value>> = OnceLock::new();
    EMPTY.get_or_init(BTreeMap::new)
}

pub(crate) fn valid_kit_entry_id(id: &str) -> bool {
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

pub(crate) fn free_kit_table_id(table: &BTreeMap<String, serde_json::Value>, base: &str) -> String {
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

pub(crate) fn format_tag_map(value: &serde_json::Value) -> String {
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

pub(crate) fn format_id_list(value: &serde_json::Value) -> String {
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

pub(crate) fn patch_effect_list_field(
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

pub(crate) const KIT_EFFECT_SCALAR_KEYS: &[&str] = &[
    "damage",
    "status",
    "status_rounds",
    "sanity",
    "heal",
    "journal",
    "condition",
];
pub(crate) const KIT_EFFECT_EXTRA_KEYS: &[&str] = &["grant", "learn"];

pub(crate) fn patch_effect_field(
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

    pub(crate) fn zones_mut(&mut self, face: DeskFace) -> &mut Vec<ScreenZone> {
        match face {
            DeskFace::Player => &mut self.player,
            DeskFace::Gm => &mut self.gm,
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
    pub(crate) undo: HashMap<String, Vec<(DeskFace, Vec<ScreenZone>)>>,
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
    pub(crate) fn enter_book(&mut self) {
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
    /// How a character is made: the form, its limits and what each choice gives.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub creation: serde_json::Value,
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
    /// Saved tests of the rules, as `enedi_core::rule_cases` reads them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<serde_json::Value>,
}

impl Book {
    /// Whether the table plays this book by the steps written in Engine.
    pub fn plays_by_steps(&self) -> bool {
        self.mechanics
            .get("procedures")
            .and_then(|document| document["procedures"].as_array())
            .is_some_and(|rows| !rows.is_empty())
    }

    /// Whether everything this book plays by is written in it: it starts empty, or it
    /// holds its steps. The editor treats both the same.
    pub fn holds_its_rules(&self) -> bool {
        self.plays_by_steps() || self.family == "blank"
    }

    /// The family whose own rules play a book saved before books held their steps.
    /// Empty for every other book, so a family's name never decides how those play.
    pub fn older_family(&self) -> &str {
        if self.plays_by_steps() {
            ""
        } else {
            &self.family
        }
    }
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

/// A family a new ruleset can open from. `id` is what gets stored; `name` is the shelf label.
#[derive(Clone, Debug, Deserialize)]
pub struct Family {
    pub id: String,
    pub name: String,
    pub says: String,
    #[serde(default)]
    pub chapters: Vec<Chapter>,
}
