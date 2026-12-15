use super::{Book, Chapter, Entry, Selection, Studio, empty_chapters, fresh_id};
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
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct OutcomeBand {
    pub name: String,
    pub min: String,
    pub max: String,
    pub consumer: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Play {
    pub name: String,
    pub cost: String,
    pub effect: String,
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
            Self::PlayCost(i) => &d.plays[i].cost,
            Self::PlayEffect(i) => &d.plays[i].effect,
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
        let target = match self {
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
            Self::PlayCost(i) => &mut d.plays[i].cost,
            Self::PlayEffect(i) => &mut d.plays[i].effect,
            Self::Die => &mut d.die,
            Self::When => &mut d.when,
            Self::Band(i) => &mut d.rows[i].band,
            Self::Result(i) => &mut d.rows[i].name,
            Self::Effect(i) => &mut d.rows[i].effect,
            Self::RowCure(i) => &mut d.rows[i].cure,
        };
        *target = value;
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
            "card" => [CardType, Cure]
                .into_iter()
                .chain((0..d.plays.len()).flat_map(|i| [PlayName(i), PlayCost(i), PlayEffect(i)]))
                .collect(),
            "table" => [Die, When]
                .into_iter()
                .chain((0..d.rows.len()).flat_map(|i| [Band(i), Result(i), Effect(i), RowCure(i)]))
                .collect(),
            _ => Vec::new(),
        }
    }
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
        let Some(book) = self.open_book_mut() else {
            return;
        };
        book.chapters.push(chapter);
        self.dirty = true;
        self.open_chapter(id);
    }

    pub fn move_rule_chapter(&mut self, by: isize) {
        let id = self.chapter.clone();
        let Some(book) = self.open_book_mut() else {
            return;
        };
        let Some(from) = book.chapters.iter().position(|chapter| chapter.id == id) else {
            return;
        };
        if let Some(to) = neighbor(from, by, book.chapters.len()) {
            book.chapters.swap(from, to);
            self.dirty = true;
        }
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
        let Some(chapter) = self
            .current_chapter_mut()
            .filter(|chapter| chapter.entries.len() < 60)
        else {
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
        let Some(chapter) = self.current_chapter_mut() else {
            return;
        };
        let Some(from) = chapter.entries.iter().position(|entry| entry.id == id) else {
            return;
        };
        if let Some(to) = neighbor(from, by, chapter.entries.len()) {
            chapter.entries.swap(from, to);
            self.dirty = true;
        }
    }

    pub fn remove_rule_entry(&mut self) {
        let Some(id) = self.rule_entry_id().map(str::to_owned) else {
            return;
        };
        let Some(chapter) = self.current_chapter_mut() else {
            return;
        };
        let Some(index) = chapter
            .entries
            .iter()
            .position(|entry| entry.id == id && chapter.may_remove_entry(entry))
        else {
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

    pub fn write_rule_field(&mut self, field: RuleField) {
        let key = field.key();
        let Some(value) = self.drafts.get(&key).map(|draft| draft.text.clone()) else {
            return;
        };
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
        self.edit_rule_entry(|entry| {
            if entry.kind != "table" {
                return false;
            }
            entry.details.ailments = !entry.details.ailments;
            true
        });
    }

    pub fn set_rule_destination(&mut self, row: usize, destination: &str) {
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
        self.edit_rule_entry(|entry| match (entry.kind.as_str(), list) {
            ("stats", "names") => update_list(&mut entry.details.names, 40, remove),
            ("card", "plays") => update_list(&mut entry.details.plays, 12, remove),
            ("table", "rows") => update_list(&mut entry.details.rows, 40, remove),
            _ => false,
        });
        self.load_fields();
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
        assert!(s.drafts.get("@engine.proc").is_none_or(|edit| edit.text.is_empty()));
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
}
