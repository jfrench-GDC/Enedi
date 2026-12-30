//! Copying a kit entry into a scenario, and a scenario row into the kit.

use super::*;

impl Studio {
    /// Ruleset Kit for the open scenario's ruleset, when that book is on the shelf.
    pub fn scenario_kit(&self) -> Option<&RulesKit> {
        let ruleset = self.open_scenario()?.ruleset.as_str();
        self.books
            .iter()
            .find(|book| book.id == ruleset)
            .map(|book| &book.kit)
    }

    pub(super) fn scenario_kit_mut(&mut self) -> Option<&mut RulesKit> {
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
                let item = Item {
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
                };
                let section = if item.is_gear() {
                    Section::Weapons
                } else {
                    Section::Items
                };
                scene.items.push(item);
                self.section = section;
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
