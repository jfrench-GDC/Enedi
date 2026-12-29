//! The journal: scenario passages, places, evidence, foes and gear a player has
//! come across.

use serde_json::{json, Map, Value};

use super::table::{refuse, Play, Table};
use super::value::*;

/// What just happened, as an authored passage would name it.
pub(crate) struct Moment<'a> {
    pub on: &'a str,
    pub what: &'a str,
    /// The encounter a foe belongs to.
    pub encounter: &'a str,
    pub stage: i64,
}

impl<'a> Moment<'a> {
    pub fn new(on: &'a str, what: &'a str) -> Self {
        Self {
            on,
            what,
            encounter: "",
            stage: 1,
        }
    }
}

fn unlock_on(entry: &Value) -> String {
    // YAML reads a bare `on` as true, so older books carry that spelling.
    let unlock = &entry["unlock"];
    text(unlock.get("on").unwrap_or_else(|| &unlock["true"]))
}

fn opens(entry: &Value, moment: &Moment) -> bool {
    let unlock = &entry["unlock"];
    if !truthy(unlock) || unlock_on(entry) != moment.on {
        return false;
    }
    let wants = |key: &str| raw_text(&unlock[key]);
    match moment.on {
        "start" => true,
        "enter" => wants("location") == moment.what,
        "talk" => {
            let stage = whole(&unlock["stage"]);
            wants("npc") == moment.what && moment.stage == if stage == 0 { 1 } else { stage }
        }
        "read" => wants("item") == moment.what,
        "examine" | "recall" => wants("feature") == moment.what,
        "learn" => wants("fact") == moment.what,
        "see_enemy" | "defeat" => {
            let enemy = wants("enemy");
            !enemy.is_empty() && (enemy == moment.what || enemy == moment.encounter)
        }
        _ => false,
    }
}

impl Table {
    /// Mark a journal row new, or updated once the player has read it.
    pub fn touch(&mut self, who: &str, entry: &str, bump: bool) {
        let entry = entry.trim();
        if entry.is_empty() {
            return;
        }
        let row = object_at(object_at(self.data_mut(who), "journal_entry_state"), entry);
        let next = match row["status"].as_str().unwrap_or_default() {
            "" => Some("new"),
            "reviewed" if bump => Some("updated"),
            _ => None,
        };
        if let Some(next) = next {
            row["status"] = json!(next);
        }
        row["updated_at"] = json!(whole(&row["updated_at"]) + 1);
    }

    pub fn review_journal(&mut self, who: &str, entry: &str) -> Play<()> {
        let who = self.resolve(who)?;
        let entry = entry.trim();
        if entry.is_empty() {
            return refuse("an entry is required");
        }
        let row = object_at(object_at(self.data_mut(&who), "journal_entry_state"), entry);
        row["status"] = json!("reviewed");
        row["updated_at"] = json!(whole(&row["updated_at"]) + 1);
        self.event("journal_review", json!({"entity": who, "entry": entry}));
        self.settle();
        Ok(())
    }

    pub(super) fn journal_entry(&self, who: &str, id: &str) -> Option<Value> {
        // A repeated id means its last passage.
        rows(&self.data(who)["journal_book"])
            .iter()
            .rfind(|entry| truthy(&entry["id"]) && raw_text(&entry["id"]) == id)
            .cloned()
    }

    /// Open every passage that waits for this moment.
    pub fn unlock(&mut self, who: &str, moment: &Moment) {
        if self.by_id(who).is_none_or(|entity| entity["kind"] != "pc") {
            return;
        }
        let found: Vec<String> = rows(&self.data(who)["journal_book"])
            .iter()
            .filter(|entry| opens(entry, moment))
            .map(|entry| raw_text(&entry["id"]))
            .collect();
        self.open_passages(who, found);
    }

    /// The passages that wait for this kind of moment, and what each waits for.
    pub(super) fn passages_after(&self, who: &str, on: &str, what: &str) -> Vec<(String, String)> {
        rows(&self.data(who)["journal_book"])
            .iter()
            .filter(|entry| entry["unlock"].is_object() && unlock_on(entry) == on)
            .map(|entry| (raw_text(&entry["id"]), raw_text(&entry["unlock"][what])))
            .filter(|(id, what)| !id.is_empty() && !what.is_empty())
            .collect()
    }

    /// Open passages by id, each with the one it adds to. Returns the new ones.
    pub(super) fn open_passages(&mut self, who: &str, found: Vec<String>) -> Vec<String> {
        let mut have = ids(&self.data(who)["journal_unlocked"]);
        let mut added = Vec::new();
        for id in found {
            if id.is_empty() || has(&have, &id) {
                continue;
            }
            let Some(entry) = self.journal_entry(who, &id) else {
                continue;
            };
            let parent = text(&entry["expands"]);
            if !parent.is_empty()
                && !has(&have, &parent)
                && self.journal_entry(who, &parent).is_some()
            {
                have.push(parent.clone());
                added.push(parent);
            }
            have.push(id.clone());
            added.push(id);
        }
        if added.is_empty() {
            return added;
        }
        self.data_mut(who)["journal_unlocked"] = json!(have);
        self.event("journal", json!({"entity": who, "unlocked": added}));
        for id in &added {
            let entry = self.journal_entry(who, id).unwrap_or_default();
            let parent = text(&entry["expands"]);
            let expands = !parent.is_empty();
            let card = if expands { &parent } else { id };
            self.touch(who, &format!("scenario:{card}"), expands);
        }
        added
    }

    pub fn foe_key(foe: &Value) -> String {
        either(
            raw_text(&foe["data"]["template"]),
            raw_text(&foe["id"]).trim(),
        )
        .trim()
        .into()
    }

    /// The foes in this place become journal cards.
    pub fn see_foes(&mut self, who: &str) {
        let foes: Vec<(String, String)> = self
            .foes_here()
            .into_iter()
            .map(|foe| (raw_text(&foe["data"]["encounter"]), Self::foe_key(foe)))
            .collect();
        let mut opened: Vec<String> = Vec::new();
        for (encounter, key) in foes {
            self.note_foe(who, &key);
            let waits = either(encounter.clone(), key);
            if waits.is_empty() || has(&opened, &waits) {
                continue;
            }
            let group = either(encounter, waits.clone());
            self.unlock(
                who,
                &Moment {
                    encounter: &group,
                    ..Moment::new("see_enemy", &waits)
                },
            );
            opened.push(waits);
        }
    }

    pub fn note_foe(&mut self, who: &str, key: &str) {
        if key.is_empty() {
            return;
        }
        let mut seen = ids(&self.data(who)["seen_enemies"]);
        if has(&seen, key) {
            return;
        }
        seen.push(key.into());
        self.data_mut(who)["seen_enemies"] = json!(seen);
        self.touch(who, &format!("enemy:{key}"), false);
    }

    /// Record gear the player has held. A page waits until it is read.
    pub fn note_item(&mut self, who: &str, item: &str) {
        let item = item.trim();
        let mut have = ids(&self.data(who)["discovered_items"]);
        if item.is_empty() || has(&have, item) {
            return;
        }
        have.push(item.into());
        self.data_mut(who)["discovered_items"] = json!(have);
        let kind = self
            .object(item)
            .map(|object| raw_text(&object["data"]["kind"]))
            .unwrap_or_default();
        if kind != "document" && kind != "clue" {
            self.touch(who, &format!("gear:{item}"), false);
        }
    }

    pub fn learn_places(&mut self, who: &str, places: &[String]) -> Vec<String> {
        let mut known = ids(&self.data(who)["known_places"]);
        let mut added = Vec::new();
        for place in places {
            if place.is_empty() || has(&known, place) {
                continue;
            }
            known.push(place.clone());
            added.push(place.clone());
            self.touch(who, &format!("location:{place}"), false);
        }
        self.data_mut(who)["known_places"] = json!(known);
        if !added.is_empty() {
            self.settle();
        }
        added
    }

    pub fn knows_fact(&self, who: &str, id: &str) -> bool {
        rows(&self.campaign["facts"])
            .iter()
            .find(|fact| fact["id"] == id)
            .is_some_and(|fact| has(&ids(&fact["known_by"]), who))
    }

    /// Newly learned facts reword waiting aims and open their passages.
    pub fn facts_learned(&mut self, who: &str, facts: &[String]) {
        self.reword_aims(facts);
        for fact in facts {
            self.fact_finishes(who, fact);
            self.unlock(who, &Moment::new("learn", fact));
        }
    }

    fn reword_aims(&mut self, facts: &[String]) {
        for (name, aim) in fields(&self.campaign["objectives"]) {
            if !aim.is_object() || aim["status"] == "complete" {
                continue;
            }
            for step in rows(&aim["updates"]) {
                let words = text(&step["description"]);
                let now = self.campaign["objectives"][&name]["description"].clone();
                if words.is_empty()
                    || !has(facts, &raw_text(&step["requires_fact"]))
                    || now == words.as_str()
                {
                    continue;
                }
                self.campaign["objectives"][&name]["description"] = json!(words);
                let payload =
                    json!({"name": name, "description": words, "previous": raw_text(&now)});
                self.event("objective_update", payload.clone());
                self.results
                    .push(super::table::tagged("objective_update", payload));
            }
        }
    }

    // -- the journal as the player opens it ------------------------------------

    /// The page a passage came from, when reading an item opened it.
    fn page_of(&self, entry: &Value) -> Option<(String, String)> {
        if unlock_on(entry) != "read" {
            return None;
        }
        let item = text(&entry["unlock"]["item"]);
        let object = self.object(&item)?;
        let page = text(&object["data"]["text"]);
        (!page.is_empty()).then(|| (page, either(raw_text(&object["name"]), item)))
    }

    pub fn journal(&self, who: &str) -> Vec<Value> {
        let mut cards: Vec<Value> = Vec::new();
        let mut waiting: Vec<(String, Value)> = Vec::new();
        let card = |id: &str, entry: &Value| {
            let mut card = json!({
                "id": id, "title": either(text(&entry["title"]), id),
                "text": text(&entry["text"]), "expansions": [],
            });
            if let Some((page, name)) = self.page_of(entry) {
                card["page"] = json!(page);
                card["page_name"] = json!(name);
            }
            card
        };
        for id in ids(&self.data(who)["journal_unlocked"]) {
            let Some(entry) = self.journal_entry(who, &id) else {
                continue;
            };
            let parent = text(&entry["expands"]);
            if parent.is_empty() {
                cards.push(card(&id, &entry));
            } else {
                waiting.push((parent, json!({"id": id, "text": text(&entry["text"])})));
            }
        }
        for (parent, part) in waiting {
            let at = match cards.iter().position(|card| card["id"] == parent.as_str()) {
                Some(at) => at,
                None => {
                    let entry = self.journal_entry(who, &parent).unwrap_or_default();
                    cards.push(card(&parent, &entry));
                    cards.len() - 1
                }
            };
            if let Some(parts) = cards[at]["expansions"].as_array_mut() {
                parts.push(part);
            }
        }
        cards
    }

    fn codex_card(&self, who: &str, section: &str, id: &str, title: &str, text: &str) -> Value {
        let entry = format!("{section}:{id}");
        let status = self.data(who)["journal_entry_state"][entry.as_str()]["status"]
            .as_str()
            .filter(|status| matches!(*status, "new" | "updated" | "reviewed"))
            .unwrap_or("new");
        json!({
            "id": entry, "section": section, "title": if title.is_empty() { id } else { title },
            "text": text, "status": status, "links": [],
        })
    }

    fn foe_source(&self, key: &str) -> Option<&Value> {
        self.by_id(key)
            .filter(|entity| entity["kind"] == "enemy")
            .or_else(|| {
                self.of_kind("enemy")
                    .find(|foe| foe["data"]["encounter"] == key || foe["data"]["template"] == key)
            })
    }

    fn foe_card(&self, who: &str, key: &str) -> Value {
        let source = self.foe_source(key);
        let title = either(
            source.map(|foe| raw_text(&foe["name"])).unwrap_or_default(),
            key,
        );
        let data = source.map_or(&Value::Null, |foe| &foe["data"]);
        let words = either(text(&data["journal"]), text(&data["description"]));
        let intel = &self.data(who)["enemy_intel"][key];
        let attacks: Vec<String> = ids(&intel["attacks"])
            .into_iter()
            .filter(|attack| !attack.trim().is_empty())
            .collect();
        let health = whole(&intel["max_hp"]);
        let mut parts: Vec<Value> = attacks
            .iter()
            .map(|attack| json!({"text": format!("Attack: {}", attack.trim())}))
            .collect();
        if health > 0 {
            parts.push(json!({"text": format!("Total health: {health}")}));
        }
        let mut card = self.codex_card(
            who,
            "enemy",
            key,
            &title,
            &either(words, format!("Encountered in the fog: {title}.")),
        );
        card["kind"] = json!("enemy");
        if !parts.is_empty() {
            card["expansions"] = json!(parts);
        }
        card["template"] = json!(key);
        let Some(source) = source else {
            return card;
        };
        card["name"] = json!(title);
        for field in ["tier", "art"] {
            let value = text(&data[field]);
            if !value.is_empty() {
                card[field] = json!(value);
            }
        }
        if let Some(attack) = attacks.first() {
            card["damage"] = json!(attack);
        }
        if health > 0 {
            card["hp"] = json!(health);
        }
        let id = raw_text(&source["id"]);
        // The last character's own list stands, as it does for each foe id.
        let found = self
            .of_kind("pc")
            .filter_map(|pc| pc["data"]["known_weak_points"].get(id.as_str()))
            .last()
            .map(ids)
            .unwrap_or_default();
        let marks: Vec<Value> = rows(&data["weak_points"])
            .iter()
            .filter(|point| {
                has(
                    &found,
                    &either(raw_text(&point["id"]), raw_text(&point["name"])),
                )
            })
            .map(|point| json!({"id": point["id"], "name": point["name"], "hint": point["hint"]}))
            .collect();
        if !marks.is_empty() {
            card["weak_points"] = json!(marks);
        }
        card
    }

    pub fn codex(&self, who: &str) -> Value {
        let data = self.data(who);
        let known = ids(&data["known_places"]);
        let scenario: Vec<Value> = self
            .journal(who)
            .into_iter()
            .map(|row| {
                let mut card = self.codex_card(
                    who,
                    "scenario",
                    &raw_text(&row["id"]),
                    &raw_text(&row["title"]),
                    &raw_text(&row["text"]),
                );
                card["expansions"] = row["expansions"].clone();
                if truthy(&row["page"]) {
                    card["page"] = row["page"].clone();
                    card["page_name"] = row["page_name"].clone();
                }
                card
            })
            .collect();
        let locations: Vec<Value> = known
            .iter()
            .filter_map(|id| self.by_id(id))
            .map(|place| {
                let data = &place["data"];
                let words = either(text(&data["journal"]), text(&data["description"]));
                let mut card = self.codex_card(
                    who,
                    "location",
                    &raw_text(&place["id"]),
                    &raw_text(&place["name"]),
                    &words,
                );
                card["kind"] = json!("location");
                card
            })
            .collect();
        let evidence: Vec<Value> = rows(&self.campaign["facts"])
            .iter()
            .filter(|fact| has(&ids(&fact["known_by"]), who))
            .filter_map(|fact| Some((fact, fact["id"].as_str()?.strip_prefix("clue-")?)))
            .map(|(fact, item)| {
                let object = self.object(item);
                let data = object.map_or(&Value::Null, |object| &object["data"]);
                let title = object.map(|object| raw_text(&object["name"]));
                let mut card = self.codex_card(
                    who,
                    "evidence",
                    item,
                    &title.unwrap_or_default(),
                    &either(text(&fact["text"]), text(&data["journal"])),
                );
                card["kind"] = json!(either(raw_text(&data["kind"]), "clue"));
                if object.is_some() && !truthy(&data["at"]) {
                    let place = ids(&data["discovers"])
                        .into_iter()
                        .find(|place| has(&known, place));
                    if let Some(place) = place {
                        card["links"] =
                            json!([{"section": "location", "id": format!("location:{place}")}]);
                    }
                }
                card
            })
            .collect();
        let mut seen = ids(&data["seen_enemies"]);
        if truthy(&self.scene(who)["threat"]) {
            for foe in self.foes_here() {
                let key = Self::foe_key(foe);
                if !key.is_empty() && !has(&seen, &key) {
                    seen.push(key);
                }
            }
        }
        let enemies: Vec<Value> = seen.iter().map(|key| self.foe_card(who, key)).collect();
        let gear: Vec<Value> = ids(&data["discovered_items"])
            .iter()
            .filter_map(|id| self.gear_card(who, id))
            .collect();
        json!({"scenario": scenario, "locations": locations, "evidence": evidence,
               "enemies": enemies, "gear": gear})
    }

    fn gear_card(&self, who: &str, id: &str) -> Option<Value> {
        let object = self.object(id)?;
        let data = &object["data"];
        let kind = raw_text(&data["kind"]);
        if kind == "document" || kind == "clue" {
            return None;
        }
        let name = raw_text(&object["name"]);
        let words = either(text(&data["journal"]), text(&data["found"]));
        let mut card = self.codex_card(who, "gear", id, &name, &either(words, name.as_str()));
        card["kind"] = json!(either(kind, "item"));
        card["name"] = json!(either(name, id));
        for (field, source) in [
            ("art", "art"),
            ("template", "template_id"),
            ("notes", "notes"),
        ] {
            let value = text(&data[source]);
            if !value.is_empty() {
                card[field] = json!(value);
            }
        }
        let abilities: Vec<&Value> = rows(&data["abilities"])
            .iter()
            .filter(|row| row.is_object())
            .collect();
        if !rows(&data["abilities"]).is_empty() {
            card["abilities"] = json!(abilities);
        }
        Some(card)
    }

    /// The aims a player may see now.
    pub fn aims(&self, known: &[String], noticed: bool) -> Vec<Value> {
        let aims: Map<String, Value> = fields(&self.campaign["objectives"]);
        aims.iter()
            .filter(|(_, aim)| aim["when"] != "noticed" || noticed)
            .filter(|(_, aim)| {
                let fact = text(&aim["requires_fact"]);
                fact.is_empty() || has(known, &fact)
            })
            .map(|(name, aim)| {
                json!({
                    "name": name, "status": aim.get("status").cloned().unwrap_or(json!("open")),
                    "description": aim.get("description").cloned().unwrap_or(json!("")),
                })
            })
            .collect()
    }
}
