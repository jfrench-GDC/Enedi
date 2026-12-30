//! Reading the selected row into its fields, and writing the fields back.

use super::*;
use enedi_core::scene_graph::LOOKS;

impl Studio {
    pub(super) fn fields_of(&self) -> (String, String) {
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
            Selection::Reaction(id) => self
                .open_scenario()
                .and_then(|s| s.reactions.iter().find(|row| row.id == *id))
                .map(|row| (row.name.clone(), row.text.clone()))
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

    pub(super) fn write_field(&mut self, selection: Selection, name: bool, text: String) {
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
            Selection::Reaction(id) => {
                if let Some(row) = self
                    .open_scenario_mut()
                    .and_then(|s| s.reactions.iter_mut().find(|row| row.id == id))
                {
                    if name {
                        row.name = text;
                    } else {
                        row.text = text;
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
                let words = (!name).then(|| (chapter.clone(), id.clone()));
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
                // The first words for a linked rule are about that rule as it is.
                if let Some((chapter, id)) = words {
                    self.first_passage(&chapter, &id);
                }
            }
            Selection::None
            | Selection::ScreenBlock { .. }
            | Selection::KitEntry { .. }
            | Selection::StatsOverview
            | Selection::Playthrough(_) => {}
        }
    }

    pub(super) fn draft_pairs(&self) -> Vec<(String, String)> {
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
                character::felt_back(&mut pairs, self.open_scenario(), id);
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
                    pairs.extend(sheet.fields.iter().flat_map(crate::sheet_parts::drafts));
                    let unwritten = LOOKS.iter().filter(|key| !sheet.has(key));
                    pairs.extend(unwritten.map(|key| (format!("sheet.{key}"), String::new())));
                }
            }
            Selection::Reaction(id) => {
                if let Some(row) = self
                    .open_scenario()
                    .and_then(|scene| scene.reactions.iter().find(|row| row.id == *id))
                {
                    let cost = serde_json::from_str(&row.cost).unwrap_or_default();
                    pairs.push(("name".into(), row.name.clone()));
                    pairs.push(("cost".into(), crate::sheet_parts::cost_text(&cost)));
                    pairs.push(("defence".into(), row.defence.clone()));
                    pairs.push(("text".into(), row.text.clone()));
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
                    | Selection::Reaction(_)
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
                    character::read(&mut person.sheet, &drafts);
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
                if let Some(scene) = self.open_scenario_mut() {
                    character::feel_back(scene, &id, &drafts);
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
                    for key in LOOKS {
                        if !sheet.has(key) && !get(&format!("sheet.{key}")).trim().is_empty() {
                            sheet.fields.push(SheetField {
                                key: (*key).into(),
                                ..Default::default()
                            });
                        }
                    }
                    for field in &mut sheet.fields {
                        field.value =
                            crate::sheet_parts::written(field, |key| drafts.get(key).cloned());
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
            Selection::Reaction(id) => {
                let cost = crate::sheet_parts::read_cost(&get("cost"));
                if cost.is_none() {
                    self.status = "Write the cost as points, such as Brawn 1.".into();
                }
                if let Some(row) = self
                    .open_scenario_mut()
                    .and_then(|scene| scene.reactions.iter_mut().find(|row| row.id == id))
                {
                    row.name = get("name");
                    row.text = get("text");
                    if let Some(cost) = cost {
                        row.cost = cost.to_string();
                    }
                    if get("defence").trim().parse::<i64>().is_ok() {
                        row.defence = get("defence").trim().to_string();
                    }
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

    pub(super) fn note_json(&mut self, label: &str, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        if serde_json::from_str::<serde_json::Value>(trimmed).is_err() {
            self.status = format!("{label} is not valid JSON yet.");
        }
    }
}
