//! The character sheet in the editor: its drafts, its rows, and the links it offers.

use std::collections::HashMap;

use enedi_core::content::{SHEET_LINES, SHEET_ROWS, SHEET_TEXTS};

use super::{CharacterSheet, Person, Scenario, Selection, SheetRow, Studio};

/// The draft that holds one field of the sheet.
pub fn word_key(field: &str) -> String {
    format!("who.{field}")
}

/// The draft that holds one cell of a list on the sheet.
pub fn cell_key(list: &str, row: usize, field: &str) -> String {
    format!("who.{list}.{row}.{field}")
}

/// The draft for what they think of a place that they know from the map.
pub fn place_key(place: &str) -> String {
    format!("who.place.{place}")
}

pub(super) fn pairs(pairs: &mut Vec<(String, String)>, person: &Person) {
    for field in SHEET_TEXTS.iter().chain(SHEET_LINES) {
        let words = person.sheet.words.get(*field).cloned().unwrap_or_default();
        let words = match *field {
            "aliases" => words.lines().collect::<Vec<_>>().join(", "),
            _ => words,
        };
        pairs.push((word_key(field), words));
    }
    for (list, fields, _) in SHEET_ROWS {
        for (at, row) in rows(person, list).iter().enumerate() {
            for field in *fields {
                let words = row.get(*field).cloned().unwrap_or_default();
                pairs.push((cell_key(list, at, field), words));
            }
        }
    }
}

fn rows<'a>(person: &'a Person, list: &str) -> &'a [SheetRow] {
    person.sheet.rows.get(list).map_or(&[], Vec::as_slice)
}

fn cell<'a>(row: &'a SheetRow, field: &str) -> &'a str {
    row.get(field).map_or("", String::as_str)
}

pub(super) fn read(sheet: &mut CharacterSheet, drafts: &HashMap<String, String>) {
    for field in SHEET_TEXTS.iter().chain(SHEET_LINES) {
        match drafts.get(&word_key(field)) {
            Some(words) if !words.is_empty() => {
                let words = match *field {
                    // Names stand on one line in the editor, and one to a line in the file.
                    "aliases" => {
                        let names = words.split(',').map(str::trim);
                        let names = names.filter(|name| !name.is_empty());
                        names.collect::<Vec<_>>().join("\n")
                    }
                    _ => words.clone(),
                };
                sheet.words.insert((*field).into(), words);
            }
            Some(_) => {
                sheet.words.remove(*field);
            }
            None => {}
        }
    }
    for (list, fields, _) in SHEET_ROWS {
        let rows = sheet.rows.get_mut(*list);
        for (at, row) in rows.into_iter().flatten().enumerate() {
            for field in *fields {
                let Some(words) = drafts.get(&cell_key(list, at, field)) else {
                    continue;
                };
                // A blank cell stays where the row has it: a thing with a name and no
                // item is one the author describes in words.
                if !words.is_empty() || row.contains_key(*field) {
                    row.insert((*field).into(), words.clone());
                }
            }
        }
    }
    read_places(sheet, drafts);
}

/// Notes on places that they know from the map. A note keeps its row when it is
/// emptied, so that the rows after it stay where their drafts are.
fn read_places(sheet: &mut CharacterSheet, drafts: &HashMap<String, String>) {
    let notes = drafts
        .iter()
        .filter_map(|(key, words)| Some((key.strip_prefix("who.place.")?, words)));
    for (place, words) in notes {
        let rows = sheet.rows.entry("known_places".into()).or_default();
        match rows.iter_mut().find(|row| cell(row, "place") == place) {
            Some(row) if row.contains_key("how") => {}
            Some(row) => {
                row.insert("note".into(), words.clone());
            }
            None if words.is_empty() => {}
            None => rows.push(SheetRow::from([
                ("place".into(), place.into()),
                ("note".into(), words.clone()),
            ])),
        }
    }
    sheet.rows.retain(|_, rows| !rows.is_empty());
}

/// How `who` feels about `about`, on their own sheet.
fn feeling<'a>(scene: &'a Scenario, who: &str, about: &str) -> &'a str {
    let person = scene.people.iter().find(|row| row.id == who);
    person
        .and_then(|person| {
            let rows = rows(person, "knows").iter();
            rows.into_iter().find(|row| cell(row, "person") == about)
        })
        .map_or("", |row| cell(row, "feels"))
}

/// Beside each person the sheet names, what that person feels in turn. And for
/// each place without a row of its own, what the person thinks of it.
pub(super) fn felt_back(pairs: &mut Vec<(String, String)>, scene: Option<&Scenario>, id: &str) {
    let Some((scene, person)) = scene.and_then(|scene| {
        let person = scene.people.iter().find(|row| row.id == id)?;
        Some((scene, person))
    }) else {
        return;
    };
    for (at, row) in rows(person, "knows").iter().enumerate() {
        let theirs = feeling(scene, cell(row, "person"), id).to_string();
        pairs.push((cell_key("knows", at, "theirs"), theirs));
    }
    let held = rows(person, "known_places");
    for place in &scene.places {
        let row = held.iter().find(|row| cell(row, "place") == place.id);
        if row.is_none_or(|row| !row.contains_key("how")) {
            let note = row.map_or("", |row| cell(row, "note")).to_string();
            pairs.push((place_key(&place.id), note));
        }
    }
}

/// Write those feelings back to the sheets they belong to.
pub(super) fn feel_back(scene: &mut Scenario, id: &str, drafts: &HashMap<String, String>) {
    let Some(person) = scene.people.iter().find(|row| row.id == id) else {
        return;
    };
    let mut felt = Vec::new();
    for (at, row) in rows(person, "knows").iter().enumerate() {
        let other = cell(row, "person");
        if let Some(words) = drafts.get(&cell_key("knows", at, "theirs")) {
            if other != id && feeling(scene, other, id) != words {
                felt.push((other.to_string(), words.clone()));
            }
        }
    }
    for (other, words) in felt {
        let Some(person) = scene.people.iter_mut().find(|row| row.id == other) else {
            continue;
        };
        let rows = person.sheet.rows.entry("knows".into()).or_default();
        match rows.iter_mut().find(|row| cell(row, "person") == id) {
            Some(row) => {
                row.insert("feels".into(), words);
            }
            None => rows.push(SheetRow::from([
                ("person".into(), id.into()),
                ("feels".into(), words),
            ])),
        }
    }
}

impl Studio {
    /// The person whose sheet fills the page.
    pub fn open_character(&self) -> Option<&Person> {
        let Selection::Person(id) = &self.selection else {
            return None;
        };
        if self.section != super::Section::People {
            return None;
        }
        self.open_scenario()?
            .people
            .iter()
            .find(|row| row.id == *id)
    }

    pub fn open_character_sheet(&mut self, id: &str) {
        self.set_section(super::Section::People.index());
        self.select_person(id);
    }

    pub fn close_character_sheet(&mut self) {
        self.selection = Selection::None;
        self.load_fields();
    }

    fn change_character(&mut self, change: impl FnOnce(&mut Person)) {
        if self.refuse_locked_scenario() {
            return;
        }
        let Selection::Person(id) = self.selection.clone() else {
            return;
        };
        let person = self
            .open_scenario_mut()
            .and_then(|scene| scene.people.iter_mut().find(|row| row.id == id));
        if let Some(person) = person {
            change(person);
            self.dirty = true;
        }
        self.load_fields();
    }

    pub fn add_character_row(&mut self, list: &str, cells: &[(&str, &str)]) {
        let row = cells
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()));
        let row: SheetRow = row.collect();
        self.change_character(|person| person.sheet.rows.entry(list.into()).or_default().push(row));
    }

    pub fn remove_character_row(&mut self, list: &str, at: usize) {
        self.change_character(|person| {
            if let Some(rows) = person.sheet.rows.get_mut(list) {
                if at < rows.len() {
                    rows.remove(at);
                }
                if rows.is_empty() {
                    person.sheet.rows.remove(list);
                }
            }
        });
    }

    /// Set some cells of one row together.
    pub fn set_character_cells(&mut self, list: &str, at: usize, cells: &[(&str, &str)]) {
        self.change_character(|person| {
            let rows = person.sheet.rows.get_mut(list);
            let Some(row) = rows.and_then(|rows| rows.get_mut(at)) else {
                return;
            };
            for (key, value) in cells {
                if value.is_empty() {
                    row.remove(*key);
                } else {
                    row.insert((*key).into(), (*value).into());
                }
            }
        });
    }

    /// Turn a line of loose notes into a row that names the person. The line moves
    /// to that row, unless it names somebody else who has no row yet.
    pub fn link_character(&mut self, line: &str, other: &str, last: bool) {
        self.change_character(|person| {
            person
                .sheet
                .rows
                .entry("knows".into())
                .or_default()
                .push(SheetRow::from([
                    ("person".into(), other.into()),
                    ("tie".into(), line.into()),
                ]));
            if last {
                let kept = person
                    .relationships
                    .lines()
                    .filter(|held| held.trim() != line);
                person.relationships = kept.collect::<Vec<_>>().join("\n");
            }
        });
    }
}
