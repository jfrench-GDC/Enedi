use super::{Book, Chapter, DesignTool, Entry, Selection, Studio, empty_chapters, fresh_id};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SHAPES: &[(&str, &str)] = &[
    ("over", "Roll over"),
    ("under", "Roll under"),
    ("hits", "Count hits"),
    ("set", "Read a set"),
    ("highest", "Keep the highest"),
    ("spend", "Spend, then roll"),
    ("rank", "Compare a rank"),
    ("table", "Read a table"),
    ("amount", "Roll an amount"),
    ("none", "No roll"),
];

pub const LANDS_ON: &[&str] = &[
    "",
    "A die face",
    "The d20",
    "A hand",
    "The room",
    "Hit points",
    "Sanity",
];

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct EntryFields {
    pub section: String,
    pub shape: String,
    pub dice: String,
    #[serde(default)]
    pub die_sides: String,
    #[serde(default)]
    pub die_count: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub bands: Vec<OutcomeBand>,
    pub job: String,
    pub rating: String,
    pub names: Vec<String>,
    pub size: i64,
    #[serde(rename = "type")]
    pub card_type: String,
    pub plays: Vec<Play>,
    pub cure: String,
    pub die: String,
    pub when: String,
    pub ailments: bool,
    pub rows: Vec<TableRow>,
    /// guidance, binding, or decision. Empty on older entries means guidance.
    #[serde(default)]
    pub authority: String,
    /// player, gm, or empty for both.
    #[serde(default)]
    pub audience: String,
    /// A decision whose answer has been recorded.
    #[serde(default)]
    pub resolved: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct OutcomeBand {
    pub name: String,
    pub min: String,
    pub max: String,
    pub consumer: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlaySpend {
    pub resource: String,
    #[serde(default)]
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum PlayCost {
    Spend(PlaySpend),
    Prose(String),
}

impl Default for PlayCost {
    fn default() -> Self {
        PlayCost::Prose(String::new())
    }
}

impl PlayCost {
    pub fn review(&self) -> &str {
        match self {
            PlayCost::Prose(text) => text,
            PlayCost::Spend(cost) => cost.resource.as_str(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VersionedEffect {
    pub operation: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub amount: i64,
    #[serde(default)]
    pub parameters: std::collections::BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KindEffect {
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum PlayEffect {
    Versioned(VersionedEffect),
    Kind(KindEffect),
    Prose(String),
}

impl Default for PlayEffect {
    fn default() -> Self {
        PlayEffect::Prose(String::new())
    }
}

impl PlayEffect {
    pub fn review(&self) -> &str {
        match self {
            PlayEffect::Prose(text) => text,
            PlayEffect::Kind(effect) => effect.kind.as_str(),
            PlayEffect::Versioned(effect) => effect.operation.as_str(),
        }
    }

    pub fn operation(&self) -> Option<&str> {
        match self {
            Self::Versioned(effect) if !effect.operation.is_empty() => Some(&effect.operation),
            Self::Kind(effect) if !effect.kind.is_empty() => Some(&effect.kind),
            _ => None,
        }
    }

    pub fn is_versioned(&self) -> bool {
        matches!(self, PlayEffect::Versioned(_))
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Play {
    pub name: String,
    pub cost: PlayCost,
    pub effect: PlayEffect,
    pub timing: String,
    pub target: String,
    pub zone: String,
}

impl Default for Play {
    fn default() -> Self {
        Self {
            name: String::new(),
            cost: PlayCost::default(),
            effect: PlayEffect::default(),
            timing: String::new(),
            target: String::new(),
            zone: String::new(),
        }
    }
}

impl Play {
    /// A resource this play spends, when the cost is structured.
    pub fn spend(&self) -> Option<(&str, i64)> {
        match &self.cost {
            PlayCost::Spend(cost) if !cost.resource.is_empty() && cost.amount > 0 => {
                Some((&cost.resource, cost.amount))
            }
            _ => None,
        }
    }

    pub fn set_recipient(&mut self, target: &str) {
        self.target = target.to_string();
        if let PlayEffect::Versioned(effect) = &mut self.effect {
            effect.target = target.to_string();
        }
    }

    pub fn amount(&self) -> Option<i64> {
        match &self.effect {
            PlayEffect::Versioned(effect) => Some(effect.amount),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct TableRow {
    pub band: String,
    pub name: String,
    pub to: String,
    pub effect: String,
    pub cure: String,
    // Not exposed by the browser editor either. Preserve authored engine-facing metadata.
    #[serde(flatten)]
    extra: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Copy)]
pub enum EntryKind {
    Rule,
    Resolution,
    Stats,
    Track,
    Clock,
    Card,
    Ailment,
    Table,
}

impl EntryKind {
    pub const ALL: [Self; 8] = [
        Self::Rule,
        Self::Resolution,
        Self::Stats,
        Self::Track,
        Self::Clock,
        Self::Card,
        Self::Ailment,
        Self::Table,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rule => "Rule",
            Self::Resolution => "Resolution",
            Self::Stats => "Stats",
            Self::Track => "Track",
            Self::Clock => "Clock",
            Self::Card => "Card",
            Self::Ailment => "Ailment",
            Self::Table => "Table",
        }
    }

    fn create(self, id: String) -> Entry {
        let mut details = EntryFields::default();
        let kind = match self {
            Self::Rule => "rule",
            Self::Resolution => {
                details.shape = "over".into();
                "resolution"
            }
            Self::Stats => "stats",
            Self::Track => {
                details.size = 5;
                "track"
            }
            Self::Clock => {
                details.size = 6;
                "clock"
            }
            Self::Card | Self::Ailment => {
                details.card_type = if matches!(self, Self::Card) {
                    "Item"
                } else {
                    "Ailment"
                }
                .into();
                "card"
            }
            Self::Table => {
                details.die = "d20".into();
                details.rows.push(TableRow::default());
                "table"
            }
        };
        Entry {
            id,
            kind: kind.into(),
            title: String::new(),
            text: String::new(),
            runs: false,
            locked: false,
            details,
        }
    }
}

#[derive(Clone, Copy)]
pub enum RuleField {
    Dice,
    DieSides,
    DieCount,
    Target,
    Job,
    Rating,
    Stat(usize),
    CardType,
    Cure,
    PlayName(usize),
    PlayCost(usize),
    PlayEffect(usize),
    PlayTarget(usize),
    Die,
    When,
    Band(usize),
    Result(usize),
    Effect(usize),
    RowCure(usize),
}

impl RuleField {
    pub fn key(self) -> String {
        match self {
            Self::Dice => "dice",
            Self::DieSides => "die-sides",
            Self::DieCount => "die-count",
            Self::Target => "target",
            Self::Job => "job",
            Self::Rating => "rating",
            Self::CardType => "card-type",
            Self::Cure => "cure",
            Self::Die => "die",
            Self::When => "when",
            Self::Stat(i) => return format!("stat-{i}"),
            Self::PlayName(i) => return format!("play-name-{i}"),
            Self::PlayCost(i) => return format!("play-cost-{i}"),
            Self::PlayEffect(i) => return format!("play-effect-{i}"),
            Self::PlayTarget(i) => return format!("play-target-{i}"),
            Self::Band(i) => return format!("band-{i}"),
            Self::Result(i) => return format!("result-{i}"),
            Self::Effect(i) => return format!("effect-{i}"),
            Self::RowCure(i) => return format!("row-cure-{i}"),
        }
        .into()
    }

    pub fn get(self, entry: &Entry) -> &str {
        let d = &entry.details;
        match self {
            Self::Dice => &d.dice,
            Self::DieSides => &d.die_sides,
            Self::DieCount => &d.die_count,
            Self::Target => &d.target,
            Self::Job => &d.job,
            Self::Rating => &d.rating,
            Self::Stat(i) => &d.names[i],
            Self::CardType => &d.card_type,
            Self::Cure => &d.cure,
            Self::PlayName(i) => &d.plays[i].name,
            Self::PlayCost(i) => d.plays[i].cost.review(),
            Self::PlayEffect(i) => d.plays[i].effect.review(),
            Self::PlayTarget(i) => &d.plays[i].target,
            Self::Die => &d.die,
            Self::When => &d.when,
            Self::Band(i) => &d.rows[i].band,
            Self::Result(i) => &d.rows[i].name,
            Self::Effect(i) => &d.rows[i].effect,
            Self::RowCure(i) => &d.rows[i].cure,
        }
    }

    fn write(self, entry: &mut Entry, value: String) {
        let d = &mut entry.details;
        match self {
            Self::PlayCost(i) => {
                if d.plays[i].cost.review() != value {
                    d.plays[i].cost = PlayCost::Prose(value);
                }
            }
            Self::PlayEffect(i) => {
                if d.plays[i].effect.review() != value {
                    d.plays[i].effect = PlayEffect::Prose(value);
                }
            }
            Self::PlayTarget(i) => d.plays[i].set_recipient(&value),
            other => {
                let target = match other {
                    Self::Dice => &mut d.dice,
                    Self::DieSides => &mut d.die_sides,
                    Self::DieCount => &mut d.die_count,
                    Self::Target => &mut d.target,
                    Self::Job => &mut d.job,
                    Self::Rating => &mut d.rating,
                    Self::Stat(i) => &mut d.names[i],
                    Self::CardType => &mut d.card_type,
                    Self::Cure => &mut d.cure,
                    Self::PlayName(i) => &mut d.plays[i].name,
                    Self::Die => &mut d.die,
                    Self::When => &mut d.when,
                    Self::Band(i) => &mut d.rows[i].band,
                    Self::Result(i) => &mut d.rows[i].name,
                    Self::Effect(i) => &mut d.rows[i].effect,
                    Self::RowCure(i) => &mut d.rows[i].cure,
                    Self::PlayCost(_) | Self::PlayEffect(_) | Self::PlayTarget(_) => unreachable!(),
                };
                *target = value;
            }
        }
    }
}

impl Entry {
    pub fn display_title(&self) -> &str {
        if self.title.trim().is_empty() {
            "Untitled entry"
        } else {
            &self.title
        }
    }

    pub(super) fn editable_fields(&self) -> Vec<RuleField> {
        use RuleField::*;
        let d = &self.details;
        match self.kind.as_str() {
            "resolution" => vec![DieSides, DieCount, Rating, Target, Job],
            "stats" => [Rating]
                .into_iter()
                .chain((0..d.names.len()).map(Stat))
                .collect(),
            "card" => {
                let mut fields = vec![CardType, Cure];
                for i in 0..d.plays.len() {
                    fields.push(PlayName(i));
                    fields.push(PlayCost(i));
                    if d.plays[i].effect.is_versioned() {
                        fields.push(PlayTarget(i));
                    } else {
                        fields.push(PlayEffect(i));
                    }
                }
                fields
            }
            "table" => [Die, When]
                .into_iter()
                .chain((0..d.rows.len()).flat_map(|i| [Band(i), Result(i), Effect(i), RowCure(i)]))
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// One Book edit, so undo returns the chapters, the open page, and the selection together.
#[derive(Clone)]
pub(super) struct BookSnap {
    book_id: String,
    chapters: Vec<super::Chapter>,
    chapter: String,
    selection: Selection,
    page: String,
    /// The procedure document on each side of a rule that moved to Engine: the
    /// one that must still be there, and the one to put back.
    moved: Option<(serde_json::Value, serde_json::Value)>,
}

impl Chapter {
    pub fn may_remove(&self) -> bool {
        !self.required && !self.entries.iter().any(|entry| entry.locked)
    }

    pub fn may_remove_entry(&self, entry: &Entry) -> bool {
        !entry.locked && (!self.required || self.entries.len() > 1)
    }
}

// Kept temporarily for model.rs callers while their save paths are in flight.
// The shared overlay now returns the authoritative chapter order and presence.

impl Studio {
    fn open_book_mut(&mut self) -> Option<&mut Book> {
        let id = self.book.as_ref()?;
        self.books.iter_mut().find(|book| &book.id == id)
    }

    fn current_chapter_mut(&mut self) -> Option<&mut Chapter> {
        let id = self.chapter.clone();
        self.open_book_mut()?
            .chapters
            .iter_mut()
            .find(|chapter| chapter.id == id)
    }

    fn rule_entry_id(&self) -> Option<&str> {
        match &self.selection {
            Selection::Entry { book, chapter, id }
                if self.book.as_ref() == Some(book) && &self.chapter == chapter =>
            {
                Some(id)
            }
            _ => None,
        }
    }

    pub fn selected_rule_entry(&self) -> Option<&Entry> {
        let id = self.rule_entry_id()?;
        self.current_chapter()?
            .entries
            .iter()
            .find(|entry| entry.id == id)
    }

    fn edit_rule_entry(&mut self, edit: impl FnOnce(&mut Entry) -> bool) {
        let Some(id) = self.rule_entry_id().map(str::to_owned) else {
            return;
        };
        let Some(entry) = self.current_chapter_mut().and_then(|chapter| {
            chapter
                .entries
                .iter_mut()
                .find(|entry| entry.id == id && !entry.locked)
        }) else {
            return;
        };
        if edit(entry) {
            self.dirty = true;
        }
    }

    pub fn available_chapters(&self) -> Vec<Chapter> {
        let Some(book) = self.open_book_doc() else {
            return Vec::new();
        };
        empty_chapters()
            .into_iter()
            .filter(|candidate| {
                book.chapters
                    .iter()
                    .all(|chapter| chapter.id != candidate.id)
            })
            .collect()
    }

    pub fn add_rule_chapter(&mut self, id: &str) {
        let Some(chapter) = self
            .available_chapters()
            .into_iter()
            .find(|chapter| chapter.id == id)
        else {
            return;
        };
        self.remember_book(None);
        let Some(book) = self.open_book_mut() else {
            return;
        };
        book.chapters.push(chapter);
        self.dirty = true;
        self.open_chapter(id);
    }

    pub fn move_rule_chapter(&mut self, by: isize) {
        let id = self.chapter.clone();
        let Some((from, to)) = self.open_book_doc().and_then(|book| {
            let from = book.chapters.iter().position(|chapter| chapter.id == id)?;
            let to = neighbor(from, by, book.chapters.len())?;
            Some((from, to))
        }) else {
            return;
        };
        self.remember_book(None);
        let Some(book) = self.open_book_mut() else {
            return;
        };
        book.chapters.swap(from, to);
        self.dirty = true;
    }

    pub fn remove_rule_chapter(&mut self) {
        let id = self.chapter.clone();
        let Some(chapter) = self
            .current_chapter()
            .filter(|chapter| chapter.may_remove())
        else {
            return;
        };
        let confirm = format!("remove-chapter:{id}");
        if !chapter.entries.is_empty() && self.pending_delete.as_deref() != Some(&confirm) {
            self.pending_delete = Some(confirm);
            return;
        }
        self.remember_book(None);
        let Some(book) = self.open_book_mut() else {
            return;
        };
        let Some(index) = book.chapters.iter().position(|chapter| chapter.id == id) else {
            return;
        };
        book.chapters.remove(index);
        let next = book
            .chapters
            .get(index)
            .or_else(|| book.chapters.last())
            .map(|chapter| chapter.id.clone())
            .unwrap_or_default();
        self.dirty = true;
        self.open_chapter(&next);
    }

    pub fn add_rule_entry(&mut self, kind: EntryKind) {
        let Some(book) = self.open_book_doc() else {
            return;
        };
        let ids = book
            .chapters
            .iter()
            .flat_map(|chapter| &chapter.entries)
            .map(|entry| entry.id.clone())
            .collect::<Vec<_>>();
        let id = fresh_id(&ids, "entry");
        let room = self
            .current_chapter()
            .is_some_and(|chapter| chapter.entries.len() < 60);
        if !room {
            return;
        }
        self.remember_book(None);
        let Some(chapter) = self.current_chapter_mut() else {
            return;
        };
        chapter.entries.push(kind.create(id.clone()));
        self.dirty = true;
        self.inspector.set_open(true);
        self.select_entry(&id);
    }

    pub fn move_rule_entry(&mut self, by: isize) {
        let Some(id) = self.rule_entry_id().map(str::to_owned) else {
            return;
        };
        let Some((from, to)) = self.current_chapter().and_then(|chapter| {
            let from = chapter.entries.iter().position(|entry| entry.id == id)?;
            let to = neighbor(from, by, chapter.entries.len())?;
            Some((from, to))
        }) else {
            return;
        };
        self.remember_book(None);
        let Some(chapter) = self.current_chapter_mut() else {
            return;
        };
        chapter.entries.swap(from, to);
        self.dirty = true;
    }

    pub fn remove_rule_entry(&mut self) {
        let Some(id) = self.rule_entry_id().map(str::to_owned) else {
            return;
        };
        let Some(index) = self.current_chapter().and_then(|chapter| {
            chapter
                .entries
                .iter()
                .position(|entry| entry.id == id && chapter.may_remove_entry(entry))
        }) else {
            return;
        };
        self.remember_book(None);
        let Some(chapter) = self.current_chapter_mut() else {
            return;
        };
        chapter.entries.remove(index);
        let next = chapter
            .entries
            .get(index)
            .or_else(|| chapter.entries.last())
            .map(|entry| entry.id.clone());
        self.dirty = true;
        if let Some(next) = next {
            self.select_entry(&next);
        } else {
            self.selection = Selection::None;
            self.load_fields();
        }
    }

    /// Store a play cost as a resource id and a positive amount.
    pub fn set_play_spend(&mut self, index: usize, resource: &str, amount: i64) {
        if !self.blank_authoring() || resource.is_empty() || amount <= 0 {
            return;
        }
        self.edit_rule_entry(|entry| {
            let Some(play) = entry.details.plays.get_mut(index) else {
                return false;
            };
            play.cost = PlayCost::Spend(PlaySpend {
                resource: resource.to_string(),
                amount,
            });
            true
        });
    }

    /// Store a play effect as one operation the procedure editor already lists.
    pub fn set_play_operation(&mut self, index: usize, operation: &str) {
        if !self.blank_authoring()
            || !crate::procedure_ui::catalogued_operations().contains(&operation)
        {
            return;
        }
        self.edit_rule_entry(|entry| {
            let Some(play) = entry.details.plays.get_mut(index) else {
                return false;
            };
            let amount = play.amount().unwrap_or(0);
            let target = play.target.clone();
            play.effect = PlayEffect::Versioned(VersionedEffect {
                operation: operation.to_string(),
                target,
                amount,
                parameters: std::collections::BTreeMap::new(),
            });
            true
        });
    }

    pub fn write_rule_field(&mut self, field: RuleField) {
        if self.blank_authoring()
            && matches!(field, RuleField::PlayCost(_) | RuleField::PlayEffect(_))
        {
            self.status = "A blank ruleset stores a resource and an operation, not prose.".into();
            return;
        }
        let key = field.key();
        let Some(value) = self.drafts.get(&key).map(|draft| draft.text.clone()) else {
            return;
        };
        self.remember_book(Some(&format!("field-{key}")));
        self.edit_rule_entry(|entry| {
            if !entry
                .editable_fields()
                .iter()
                .any(|field| field.key() == key)
            {
                return false;
            }
            field.write(entry, value);
            true
        });
    }

    pub fn set_rule_shape(&mut self, shape: &str) {
        self.remember_book(Some("shape"));
        self.edit_rule_entry(|entry| {
            if entry.kind != "resolution" || !SHAPES.iter().any(|(id, _)| *id == shape) {
                return false;
            }
            entry.details.shape = shape.into();
            true
        });
    }

    pub fn write_rule_size(&mut self) {
        let Some(size) = self.rule_size_edit.as_i64() else {
            return;
        };
        self.remember_book(Some("size"));
        self.edit_rule_entry(|entry| {
            let range = match entry.kind.as_str() {
                "track" => (0, 40),
                "clock" => (2, 24),
                _ => return false,
            };
            if !(range.0..=range.1).contains(&size) || size == entry.details.size {
                return false;
            }
            entry.details.size = size;
            true
        });
    }

    pub fn toggle_rule_ailments(&mut self) {
        self.remember_book(None);
        self.edit_rule_entry(|entry| {
            if entry.kind != "table" {
                return false;
            }
            entry.details.ailments = !entry.details.ailments;
            true
        });
    }

    pub fn set_rule_destination(&mut self, row: usize, destination: &str) {
        self.remember_book(Some(&format!("lands-{row}")));
        self.edit_rule_entry(|entry| {
            if entry.kind != "table" || !entry.details.ailments || !LANDS_ON.contains(&destination)
            {
                return false;
            }
            let Some(row) = entry.details.rows.get_mut(row) else {
                return false;
            };
            row.to = destination.into();
            true
        });
    }

    pub fn update_rule_list(&mut self, list: &str, remove: Option<usize>) {
        self.remember_book(None);
        self.edit_rule_entry(|entry| match (entry.kind.as_str(), list) {
            ("stats", "names") => update_list(&mut entry.details.names, 40, remove),
            ("card", "plays") => update_list(&mut entry.details.plays, 12, remove),
            ("table", "rows") => update_list(&mut entry.details.rows, 40, remove),
            _ => false,
        });
        self.load_fields();
    }

    pub fn book_page(&self) -> &'static str {
        match self
            .drafts
            .get("@book.page")
            .map(|edit| edit.text.as_str())
            .unwrap_or("")
        {
            "write" => "write",
            "connections" => "connections",
            "authority" | "decisions" | "rule" => "authority",
            "preview" | "table" => "preview",
            _ => "entry",
        }
    }

    pub fn set_book_page(&mut self, page: &str) {
        let page = match page {
            "write" => "write",
            "connections" => "connections",
            "authority" | "decisions" | "rule" => "authority",
            "preview" | "table" => "preview",
            _ => "entry",
        };
        self.draft_mut("@book.page").text = page.to_string();
    }

    pub fn book_preview(&self) -> &'static str {
        if self
            .drafts
            .get("@book.preview")
            .is_some_and(|edit| edit.text == "gm")
        {
            "gm"
        } else {
            "player"
        }
    }

    pub fn set_book_preview(&mut self, audience: &str) {
        self.draft_mut("@book.preview").text =
            if audience == "gm" { "gm" } else { "player" }.into();
    }

    pub fn can_undo_book(&self) -> bool {
        !self.book_undo.is_empty()
            || self
                .book
                .as_ref()
                .is_some_and(|id| self.designer.can_undo(id))
    }

    pub fn can_redo_book(&self) -> bool {
        !self.book_redo.is_empty()
    }

    pub fn undo_authoring(&mut self) {
        if self.design_tool() == Some(DesignTool::Table) {
            if let Some(id) = self.book.clone() {
                if self.designer.can_undo(&id) {
                    self.undo_screen_layout();
                    return;
                }
            }
        }
        self.undo_book();
    }

    pub fn undo_book(&mut self) {
        let Some(previous) = self.book_undo.pop() else {
            return;
        };
        let Some(moved) = self.move_back(&previous) else {
            return;
        };
        if let Some(now) = self.capture_book() {
            self.book_redo.push(BookSnap { moved, ..now });
        }
        self.book_coalesce = None;
        self.restore_book(previous);
    }

    pub fn redo_book(&mut self) {
        let Some(next) = self.book_redo.pop() else {
            return;
        };
        let Some(moved) = self.move_back(&next) else {
            return;
        };
        if let Some(now) = self.capture_book() {
            self.book_undo.push(BookSnap { moved, ..now });
        }
        self.book_coalesce = None;
        self.restore_book(next);
    }

    /// Put a moved rule back where it was, and say how to move it again. `None`
    /// when Engine changed it since: undo would then lose that work, or leave
    /// the rule written twice.
    #[allow(clippy::type_complexity)]
    fn move_back(
        &mut self,
        snap: &BookSnap,
    ) -> Option<Option<(serde_json::Value, serde_json::Value)>> {
        let Some((there, back)) = snap.moved.clone() else {
            return Some(None);
        };
        if self.mechanic("procedures").unwrap_or_default() != there {
            self.status = "Engine changed after this rule moved. Change the rule there.".into();
            return None;
        }
        if back.is_null() {
            let open = self.book.clone();
            if let Some(book) = self
                .books
                .iter_mut()
                .find(|book| Some(&book.id) == open.as_ref())
            {
                book.mechanics.remove("procedures");
            }
        } else {
            self.set_mechanic("procedures", back.clone());
        }
        Some(Some((back, there)))
    }

    /// Start an undo step for a rule that moves to Engine.
    pub(crate) fn remember_move(&mut self) {
        self.remember_book(None);
        let before = self.mechanic("procedures").unwrap_or_default();
        if let Some(snap) = self.book_undo.last_mut() {
            snap.moved = Some((serde_json::Value::Null, before));
        }
    }

    /// The move is done. Undo works while Engine still holds this document.
    pub(crate) fn settle_move(&mut self) {
        let after = self.mechanic("procedures").unwrap_or_default();
        if let Some((there, _)) = self
            .book_undo
            .last_mut()
            .and_then(|snap| snap.moved.as_mut())
        {
            *there = after;
        }
        self.load_fields();
    }

    /// Replace the open entry with the same entry, rewritten.
    pub(crate) fn put_rule_entry(&mut self, next: Entry) {
        self.edit_rule_entry(|entry| {
            *entry = next;
            true
        });
    }

    pub(super) fn remember_book(&mut self, key: Option<&str>) {
        let Some(snap) = self.capture_book() else {
            return;
        };
        if let Some(key) = key {
            if self.book_coalesce.as_deref() == Some(key) {
                return;
            }
            self.book_coalesce = Some(key.to_string());
        } else {
            self.book_coalesce = None;
        }
        self.book_redo.clear();
        if self.book_undo.len() == 40 {
            self.book_undo.remove(0);
        }
        self.book_undo.push(snap);
    }

    fn capture_book(&self) -> Option<BookSnap> {
        let book_id = self.book.clone()?;
        let chapters = self.open_book_doc()?.chapters.clone();
        Some(BookSnap {
            book_id,
            chapters,
            chapter: self.chapter.clone(),
            selection: self.selection.clone(),
            page: self.book_page().to_string(),
            moved: None,
        })
    }

    fn restore_book(&mut self, snap: BookSnap) {
        let BookSnap {
            book_id,
            chapters,
            chapter,
            selection,
            page,
            moved: _,
        } = snap;
        if let Some(book) = self.books.iter_mut().find(|book| book.id == book_id) {
            book.chapters = chapters;
        }
        self.book = Some(book_id);
        self.chapter = chapter;
        self.selection = selection;
        self.draft_mut("@book.page").text = page;
        self.draft_mut("@rules.focus").text = "book".into();
        self.screens = false;
        self.engine = false;
        self.world = false;
        self.kit = false;
        self.overview = false;
        self.dirty = true;
        let title = self
            .current_chapter()
            .map(|chapter| chapter.title.clone())
            .unwrap_or_default();
        self.draft_mut("@book.chapter-title").text = title;
        self.load_fields();
    }

    pub fn write_chapter_title(&mut self) {
        if !self.book_editable() {
            return;
        }
        let text = self
            .drafts
            .get("@book.chapter-title")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let current = self
            .current_chapter()
            .map(|chapter| chapter.title.clone())
            .unwrap_or_default();
        if text == current {
            return;
        }
        self.remember_book(Some("chapter-title"));
        if let Some(chapter) = self.current_chapter_mut() {
            chapter.title = text;
            self.dirty = true;
        }
    }

    pub fn set_chapter_audience(&mut self, audience: &str) {
        if !self.book_editable() || !matches!(audience, "" | "player" | "gm") {
            return;
        }
        if self
            .current_chapter()
            .is_some_and(|chapter| chapter.audience == audience)
        {
            return;
        }
        self.remember_book(Some("chapter-audience"));
        if let Some(chapter) = self.current_chapter_mut() {
            chapter.audience = audience.to_string();
            self.dirty = true;
        }
    }

    pub fn add_blank_chapter(&mut self) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to add a chapter.".into();
            return;
        }
        let ids = self
            .open_book_doc()
            .map(|book| {
                book.chapters
                    .iter()
                    .map(|chapter| chapter.id.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if ids.is_empty() && self.book.is_none() {
            return;
        }
        let id = fresh_id(&ids, "chapter");
        self.remember_book(None);
        let Some(book) = self.open_book_mut() else {
            return;
        };
        book.chapters.push(Chapter {
            id: id.clone(),
            title: "New chapter".into(),
            about: String::new(),
            entries: Vec::new(),
            required: false,
            audience: String::new(),
        });
        self.dirty = true;
        self.open_chapter(&id);
    }

    pub fn add_book_decision(&mut self) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to add a decision.".into();
            return;
        }
        let before = self.current_chapter().map(|chapter| chapter.entries.len());
        self.add_rule_entry(EntryKind::Rule);
        let grew = self.current_chapter().map(|chapter| chapter.entries.len()) != before;
        if !grew {
            return;
        }
        let id = self.rule_entry_id().map(str::to_owned);
        if let Some(id) = id {
            if let Some(entry) = self
                .current_chapter_mut()
                .and_then(|chapter| chapter.entries.iter_mut().find(|entry| entry.id == id))
            {
                entry.title = "New decision".into();
                entry.details.authority = "decision".into();
                entry.details.job = "gm".into();
            }
        }
        self.dirty = true;
        self.load_fields();
    }

    pub fn set_entry_authority(&mut self, authority: &str) {
        if !self.book_editable() || !matches!(authority, "guidance" | "binding" | "decision") {
            return;
        }
        if self
            .selected_rule_entry()
            .is_some_and(|entry| entry.details.authority == authority)
        {
            return;
        }
        self.remember_book(Some("authority"));
        self.edit_rule_entry(|entry| {
            entry.details.authority = authority.to_string();
            true
        });
    }

    pub fn set_decision_role(&mut self, role: &str) {
        if !self.book_editable() || !matches!(role, "player" | "gm" | "author") {
            return;
        }
        if self
            .selected_rule_entry()
            .is_some_and(|entry| entry.details.job == role)
        {
            return;
        }
        self.remember_book(Some("decision-role"));
        self.edit_rule_entry(|entry| {
            entry.details.authority = "decision".into();
            entry.details.job = role.to_string();
            true
        });
    }

    pub fn set_decision_resolved(&mut self, resolved: bool) {
        if !self.book_editable() {
            return;
        }
        if self
            .selected_rule_entry()
            .is_some_and(|entry| entry.details.resolved == resolved)
        {
            return;
        }
        self.remember_book(Some("decision-resolved"));
        self.edit_rule_entry(|entry| {
            entry.details.resolved = resolved;
            true
        });
    }

    pub fn set_entry_audience(&mut self, audience: &str) {
        if !self.book_editable() || !matches!(audience, "" | "player" | "gm") {
            return;
        }
        if self
            .selected_rule_entry()
            .is_some_and(|entry| entry.details.audience == audience)
        {
            return;
        }
        self.remember_book(Some("entry-audience"));
        self.edit_rule_entry(|entry| {
            entry.details.audience = audience.to_string();
            true
        });
    }

    /// Procedures with no book entry yet.
    pub fn unplaced_procedures(&self) -> Vec<(String, String)> {
        let Some(book) = self.open_book_doc() else {
            return Vec::new();
        };
        let placed = book
            .chapters
            .iter()
            .flat_map(|chapter| &chapter.entries)
            .map(|entry| entry.id.as_str())
            .collect::<std::collections::HashSet<_>>();
        book.mechanics
            .get("procedures")
            .and_then(|doc| doc.get("procedures"))
            .and_then(|value| value.as_array())
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| {
                        let id = row.get("id").and_then(|value| value.as_str()).unwrap_or("");
                        if id.is_empty() || placed.contains(id) {
                            return None;
                        }
                        let title = row
                            .get("label")
                            .and_then(|value| value.as_str())
                            .filter(|text| !text.is_empty())
                            .unwrap_or(id);
                        Some((id.to_string(), title.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn place_procedure(&mut self, id: &str) {
        if !self.book_editable() || id.is_empty() {
            return;
        }
        let title = self
            .unplaced_procedures()
            .into_iter()
            .find(|(proc, _)| proc == id)
            .map(|(_, title)| title)
            .unwrap_or_else(|| id.to_string());
        let taken = self.open_book_doc().is_some_and(|book| {
            book.chapters
                .iter()
                .flat_map(|chapter| &chapter.entries)
                .any(|entry| entry.id == id)
        });
        if taken
            || self
                .current_chapter()
                .is_none_or(|chapter| chapter.entries.len() >= 60)
        {
            return;
        }
        self.remember_book(None);
        let Some(chapter) = self.current_chapter_mut() else {
            return;
        };
        let mut entry = EntryKind::Rule.create(id.to_string());
        entry.title = title;
        entry.details.authority = "binding".into();
        chapter.entries.push(entry);
        self.dirty = true;
        self.inspector.set_open(true);
        self.select_entry(id);
    }
}

fn update_list<T: Default>(list: &mut Vec<T>, max: usize, remove: Option<usize>) -> bool {
    match remove {
        Some(i) if i < list.len() => {
            list.remove(i);
            true
        }
        None if list.len() < max => {
            list.push(T::default());
            true
        }
        _ => false,
    }
}

fn neighbor(index: usize, by: isize, length: usize) -> Option<usize> {
    index
        .checked_add_signed(by)
        .filter(|to| *to < length && *to != index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::TextEdit;

    #[test]
    fn authoring_keeps_selection_stable_and_writes_typed_values() {
        let mut s = Studio::sample();
        s.draft_name = TextEdit::new("Studio rulebook model test");
        s.draft_family = "blank".into();
        s.write_ruleset();
        s.add_rule_chapter("sheet");
        s.add_rule_chapter("scene");
        s.dirty = false;
        s.move_rule_chapter(-1);
        assert!(s.dirty);
        assert_eq!(s.chapter, "scene");
        let ids = s
            .open_book_doc()
            .unwrap()
            .chapters
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>();
        assert!(ids.ends_with(&["scene", "sheet"]));
        s.add_rule_entry(EntryKind::Table);
        s.toggle_rule_ailments();
        s.set_rule_destination(0, "A hand");
        let effect = RuleField::Effect(0);
        *s.draft_mut(&effect.key()) = TextEdit::new("Lose a die");
        s.write_rule_field(effect);
        s.update_rule_list("rows", None);
        s.update_rule_list("rows", Some(1));
        let table_id = s.selected_rule_entry().unwrap().id.clone();
        s.add_rule_entry(EntryKind::Clock);
        s.rule_size_edit.set_value(Some(8.0));
        s.write_rule_size();
        s.move_rule_entry(-1);
        assert_eq!(s.current_chapter().unwrap().entries[0].details.size, 8);
        s.remove_rule_entry();
        let entry = s.selected_rule_entry().unwrap();
        assert_eq!(entry.id, table_id);
        assert_eq!(entry.details.rows[0].effect, "Lose a die");
        assert_eq!(entry.details.rows[0].to, "A hand");
        s.remove_rule_chapter();
        assert_eq!(s.chapter, "scene");
        s.remove_rule_chapter();
        assert_ne!(s.chapter, "scene");
        assert!(s.available_chapters().iter().any(|c| c.id == "scene"));
        assert!(s.dirty);
    }

    #[test]
    fn protected_entries_can_move_but_not_be_written_or_removed() {
        let mut s = Studio::sample();
        s.open_rules_book("dicebound");
        s.open_chapter("resolution");
        let before = s.selected_rule_entry().unwrap().clone();
        assert!(before.locked);
        s.name_edit = TextEdit::new("Do not write");
        s.write_name();
        s.remove_rule_entry();
        s.remove_rule_chapter();
        s.move_rule_entry(1);
        let chapter = s.current_chapter().unwrap();
        assert_eq!(chapter.entries[1].id, before.id);
        assert_eq!(chapter.entries[1].title, before.title);
    }

    #[test]
    fn open_in_engine_returns_to_the_same_entry() {
        let mut s = Studio::sample();
        s.draft_name = TextEdit::new("Open Entry");
        s.write_ruleset();
        s.add_rule_chapter("reading");
        s.add_rule_entry(EntryKind::Rule);
        let id = s.selected_rule_entry().unwrap().id.clone();
        s.open_entry_in_engine(&id);
        assert_eq!(s.drafts.get("@engine.pane").unwrap().text, "procedures");
        assert!(s.status.contains(&id));
        assert!(
            s.drafts
                .get("@engine.proc")
                .is_none_or(|edit| edit.text.is_empty())
        );
        s.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "revision": "1",
                "procedures": [{"id": id, "label": "The rule", "steps": []}]
            }),
        );
        s.open_entry_in_engine(&id);
        assert_eq!(s.drafts.get("@engine.proc").unwrap().text, id);
    }

    #[test]
    fn a_versioned_play_keeps_its_amount_when_the_target_changes() {
        let raw = r#"{
            "name": "Send",
            "timing": "play",
            "target": "ally",
            "zone": "hand",
            "cost": {"resource": "action", "amount": 1},
            "effect": {
                "operation": "move",
                "target": "ally",
                "amount": 2,
                "parameters": {"what": "counters"}
            }
        }"#;
        let play: Play = serde_json::from_str(raw).unwrap();
        let again: Play = serde_json::from_str(&serde_json::to_string(&play).unwrap()).unwrap();
        let mut third: Play =
            serde_json::from_str(&serde_json::to_string(&again).unwrap()).unwrap();
        third.set_recipient("opponent");
        assert_eq!(third.amount(), Some(2));
        assert_eq!(third.target, "opponent");
        match third.effect {
            PlayEffect::Versioned(effect) => {
                assert_eq!(effect.target, "opponent");
                assert_eq!(effect.amount, 2);
                assert_eq!(effect.parameters["what"], "counters");
            }
            _ => panic!("the effect stayed versioned"),
        }
        let prose: Play = serde_json::from_value(serde_json::json!({
            "name": "Push",
            "cost": "2",
            "effect": "Take a chance."
        }))
        .unwrap();
        assert!(matches!(prose.cost, PlayCost::Prose(ref text) if text == "2"));
        assert!(matches!(prose.effect, PlayEffect::Prose(ref text) if text == "Take a chance."));
        let bad = serde_json::from_value::<Play>(serde_json::json!({
            "name": "Send",
            "cost": {"resource": "action", "amount": 1},
            "effect": {"nope": 1}
        }));
        assert!(bad.is_err(), "an unsupported effect is refused");
    }
}
