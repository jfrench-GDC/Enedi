//! The people, items, facts, and other rows a scenario holds.

use super::*;

/// Drop every exit, door and position that names a place no longer in the draft.
/// The answer names who and what stood there, since they now stand nowhere.
fn forget_place(scene: &mut Scenario, id: &str) -> String {
    for place in &mut scene.places {
        place.exits.retain(|exit| exit != id);
        place.doors.retain(|door| door.to != id);
    }
    if scene.ending == id {
        scene.ending.clear();
    }
    let mut left = Vec::new();
    for person in scene.people.iter_mut().filter(|row| row.place == id) {
        person.place.clear();
        left.push(person.name.clone());
    }
    for person in &mut scene.people {
        if let Some(rows) = person.sheet.rows.get_mut("known_places") {
            rows.retain(|row| row.get("place").is_none_or(|place| place != id));
        }
        let things = person.sheet.rows.get_mut("hidden_things");
        for thing in things.into_iter().flatten() {
            if thing.get("at").is_some_and(|at| at == id) {
                thing.remove("at");
            }
        }
    }
    for item in scene.items.iter_mut().filter(|row| row.at == id) {
        item.at.clear();
        item.feature.clear();
        left.push(item.name.clone());
    }
    for threat in scene.threats.iter_mut().filter(|row| row.place == id) {
        threat.place.clear();
        left.push(threat.name.clone());
    }
    if left.is_empty() {
        String::new()
    } else {
        format!(" Now without a place: {}.", left.join(", "))
    }
}

impl Studio {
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

    pub fn select_reaction(&mut self, id: &str) {
        self.selection = Selection::Reaction(id.to_string());
        self.section = Section::Sheets;
        self.load_fields();
    }

    /// Whether the open scenario's rulebook plays by the steps written in Engine.
    pub fn scene_plays_by_steps(&self) -> bool {
        self.open_scenario().is_some_and(|scene| {
            let book = self.books.iter().find(|book| book.id == scene.ruleset);
            book.is_some_and(|book| book.plays_by_steps())
        })
    }

    /// The shelf as it was before books held their own steps, for tests of what only
    /// those books can use.
    #[cfg(test)]
    pub fn books_before_steps(&mut self) {
        for book in &mut self.books {
            book.mechanics.remove("procedures");
            if let Some(kit) = crate::rules_catalog::kit_before_steps(&book.id) {
                book.kit = kit;
            }
        }
    }

    /// Defences belong to rules that answer an attack with dice.
    pub fn scenario_has_reactions(&self) -> bool {
        self.open_scenario().is_some_and(|scene| {
            !scene.reactions.is_empty()
                || self
                    .books
                    .iter()
                    .any(|book| book.id == scene.ruleset && book.older_family() == "dicebound")
        })
    }

    /// One point of the first attribute a book lists, as a cost to start from.
    pub(super) fn first_attribute(
        &self,
        book: impl Fn(&Book) -> bool,
    ) -> serde_json::Map<String, serde_json::Value> {
        let listed = self.books.iter().find(|row| book(row));
        let first = listed
            .and_then(|book| book.mechanics.get("attributes"))
            .and_then(|names| names[0].as_str());
        first
            .map(|name| (name.to_string(), serde_json::json!(1)))
            .into_iter()
            .collect()
    }

    pub fn add_reaction(&mut self) {
        if self.refuse_locked_scenario() {
            return;
        }
        let ruleset = self.open_scenario().map(|scene| scene.ruleset.clone());
        let spent = self.first_attribute(|book| Some(&book.id) == ruleset.as_ref());
        let cost = serde_json::Value::Object(spent).to_string();
        let Some(scene) = self.open_scenario_mut() else {
            return;
        };
        let taken: Vec<String> = scene.reactions.iter().map(|row| row.id.clone()).collect();
        let id = fresh_id(&taken, "reaction");
        scene.reactions.push(Reaction {
            id: id.clone(),
            name: "New reaction".into(),
            cost,
            defence: "2".into(),
            text: String::new(),
        });
        self.select_reaction(&id);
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
        let ruleset = self
            .open_scenario()
            .map(|scene| scene.ruleset.clone())
            .unwrap_or_default();
        let sheet = self.ruleset_sheet(&ruleset);
        let Some(scene) = self.open_scenario_mut() else {
            return;
        };
        let taken: Vec<String> = scene.sheets.iter().map(|sheet| sheet.id.clone()).collect();
        let id = fresh_id(&taken, "sheet");
        scene.sheets.push(Sheet {
            id: id.clone(),
            name: "New character".into(),
            ..sheet
        });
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
        let mut left = String::new();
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
            Selection::Reaction(id) => edit_id!(scene.reactions, id),
            Selection::Fact(id) => edit_id!(scene.facts, id),
            Selection::Aim(index) => edit(&mut scene.aims, Some(*index), step),
            _ => None,
        };
        if let (Selection::Place(id), None, Some(_)) = (&selection, step, moved_to) {
            left = forget_place(scene, id);
        }
        let Some(index) = moved_to else {
            self.status = "There is no row in that direction.".into();
            return;
        };
        if step.is_none() {
            self.status = "Removed from the draft. Check references before saving.".into();
            if let Selection::Place(id) = &selection {
                if *id == self.focus {
                    self.focus.clear();
                }
                // A link still on offer would lead to the place that is gone.
                let names = |link: &Option<(String, String)>| {
                    link.as_ref()
                        .is_some_and(|(from, to)| from == id || to == id)
                };
                if names(&self.board_reverse) {
                    self.board_reverse = None;
                }
                if names(&self.graph_edge) {
                    self.graph_edge = None;
                }
                self.status = format!("Removed the place and the exits that led to it.{left}");
            }
            self.selection = Selection::None;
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

    pub(super) fn select_first_in_section(&mut self) {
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
            Section::Rules => None,
        });
        self.selection = choice.flatten().unwrap_or(Selection::None);
        if self.section == Section::Stats {
            crate::stats::refresh_dashboard(self);
        }
        self.load_fields();
    }
}
