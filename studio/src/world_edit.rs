//! Edits to a ruleset's world catalog (climates, statuses, surfaces, trigger kinds, clock
//! types and ops) as data, one change at a time. The World screen reads and writes the same
//! catalog the engine reads, so there is no JSON to type. Defaults mirror
//! `engine/dmcore/world.py`.

use rune_kit::NumberFieldState;
use serde_json::{Map, Value, json};

use crate::model::Studio;

/// Trigger kinds the engine always has; they cannot be removed from a catalog.
pub const BUILT_IN_TRIGGERS: &[&str] = &[
    "place_round",
    "combat_round",
    "world_round",
    "status_tick",
    "item_use",
    "move",
    "attack",
    "attack_count",
    "stat_below",
    "stat_above",
    "stat_equals",
    "event",
    "manual",
    "threat",
];
/// Clock ops the engine runs; they cannot be removed from a catalog.
pub const BUILT_IN_OPS: &[&str] = &[
    "note",
    "cast_off",
    "close_in",
    "draw",
    "wake",
    "climate",
    "status",
    "break_item",
    "unlock_ability",
    "emit_event",
    "effect",
];
/// Clock types the engine always has.
pub const BUILT_IN_CLOCK_TYPES: &[&str] = &["place", "battle", "narrative", "status", "item"];

/// What a trigger kind or a clock op can ask for. Each one is a field the clock inspector
/// knows how to draw; a name outside this list would have no control.
pub const PARAMS: &[(&str, &str)] = &[
    ("status", "Status"),
    ("ability", "Ability"),
    ("from", "From place"),
    ("to", "To place"),
    ("arrive", "On arrival"),
    ("leave", "On leaving"),
    ("role", "Hits taken or dealt"),
    ("n", "Count"),
    ("compare", "Comparison"),
    ("stat", "Stat"),
    ("value", "Value"),
    ("who", "Who"),
    ("event", "Event name"),
    ("climate", "Climate"),
    ("encounter", "Encounter"),
    ("rounds", "Rounds"),
    ("text", "Text"),
    ("effect", "Effect"),
];

/// What a clock can attach to.
pub const ATTACH: &[(&str, &str)] = &[
    ("place", "A place"),
    ("enemy", "An enemy"),
    ("npc", "A person"),
    ("pc", "A player"),
    ("item", "An item"),
    ("world", "The whole world"),
];

/// Journal unlock verbs the engine fires.
pub const UNLOCK_VERBS: &[(&str, &str)] = &[
    ("start", "At the start"),
    ("enter", "On entering a place"),
    ("talk", "On talking"),
    ("read", "On reading"),
    ("examine", "On examining"),
    ("recall", "On recalling"),
    ("see_enemy", "On seeing an enemy"),
    ("learn", "On learning a fact"),
    ("defeat", "On defeating an enemy"),
    ("take", "On taking an item"),
    ("arrive", "On arriving"),
];

fn strings(items: &[&str]) -> Value {
    Value::Array(items.iter().map(|item| json!(item)).collect())
}

fn labelled(rows: &[(&str, &str, &[&str])]) -> Value {
    let mut map = Map::new();
    for (id, label, params) in rows {
        map.insert((*id).into(), json!({"label": label, "params": params}));
    }
    Value::Object(map)
}

/// A full default catalog.
pub fn default_world() -> Value {
    json!({
        "climates": {
            "lit": {"label": "Lit", "severity": -1, "vision": 0, "sanity": 0, "entry_heal": 1},
            "dim": {"label": "Dim", "severity": 0, "vision": 0, "sanity": 0, "entry_heal": 0},
            "fog": {"label": "Fog", "severity": 1, "vision": 1, "sanity": -1, "entry_heal": 0, "weather": true},
            "darkness": {"label": "Darkness", "severity": 2, "vision": 2, "sanity": -2, "entry_heal": 0},
            "pitch": {"label": "Pitch black", "severity": 3, "vision": 3, "sanity": -3, "entry_heal": 0},
        },
        "damage_tags": strings(&[
            "cut", "pierce", "blunt", "smash", "throw", "puzzle", "perception", "fire", "cold",
            "poison", "holy", "psychic",
        ]),
        "surfaces": strings(&["wood", "stone", "gravel", "leaves", "mud"]),
        "statuses": strings(&["Bleeding", "Confused", "Frenzied", "Knocked Down", "Exposed", "Hunted"]),
        "unlock_triggers": strings(&["start", "read", "talk", "learn", "examine", "take", "arrive"]),
        "npc_line_keys": strings(&[
            "ask", "stay", "plea_success", "plea_fail", "knife_resolve", "knife_force",
            "knife_force_fail", "knife_hold", "knife_fail",
        ]),
        "trigger_kinds": labelled(&[
            ("place_round", "Place round", &[]),
            ("combat_round", "Combat round", &[]),
            ("world_round", "World round", &[]),
            ("status_tick", "Status tick", &["status"]),
            ("item_use", "Item used", &["ability"]),
            ("move", "Moved", &["from", "to", "arrive", "leave"]),
            ("attack", "Attack", &["role"]),
            ("attack_count", "Attack count", &["role", "n", "compare"]),
            ("stat_below", "Stat below", &["stat", "value", "who"]),
            ("stat_above", "Stat above", &["stat", "value", "who"]),
            ("stat_equals", "Stat equals", &["stat", "value", "who"]),
            ("event", "Named event", &["event"]),
            ("manual", "Manual", &[]),
            ("threat", "Threat live", &[]),
        ]),
        "clock_types": {
            "place": {"label": "Place", "attach": ["place"], "default_when": {"kind": "place_round"}},
            "battle": {"label": "Battle", "attach": ["enemy"], "default_when": {"kind": "combat_round"}},
            "narrative": {"label": "Narrative", "attach": ["world", "place", "npc", "pc"], "default_when": {"kind": "event"}},
            "status": {"label": "Status", "attach": ["pc", "enemy", "npc"], "default_when": {"kind": "status_tick"}},
            "item": {"label": "Item", "attach": ["item"], "default_when": {"kind": "item_use"}},
        },
        "clock_ops": labelled(&[
            ("note", "Note", &["text"]),
            ("cast_off", "Cast off", &[]),
            ("close_in", "Close in", &[]),
            ("draw", "Draw encounter", &["encounter"]),
            ("wake", "Wake encounter", &[]),
            ("climate", "Set climate", &["climate"]),
            ("status", "Apply status", &["status", "rounds"]),
            ("break_item", "Break item", &["text"]),
            ("unlock_ability", "Unlock ability", &["ability"]),
            ("emit_event", "Emit event", &["event"]),
            ("effect", "Run effects", &["effect"]),
        ]),
    })
}

/// A lowercase id for a typed name: letters, digits, `-` and `_`.
pub fn slug(name: &str) -> String {
    let text = name.trim().to_lowercase().replace(' ', "-");
    text.chars()
        .filter(|ch| ch.is_alphanumeric() || *ch == '-' || *ch == '_')
        .take(40)
        .collect()
}

impl Studio {
    /// The state behind a number box. One that is not being typed in follows `initial`.
    pub fn rules_number_mut(&mut self, key: &str, initial: Option<f64>) -> &mut NumberFieldState {
        let state = self
            .rules_numbers
            .entry(key.to_string())
            .or_insert_with(|| NumberFieldState::new(initial));
        if !state.is_focused() && state.value() != initial {
            *state = NumberFieldState::new(initial);
        }
        state
    }

    /// Fill any section the open ruleset has not written yet, so the screen shows what the
    /// engine will actually use. Saved with the ruleset.
    pub fn world_seed_defaults(&mut self) {
        let id = self.book.clone();
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == id.as_ref())
        else {
            return;
        };
        if book.built_in {
            return;
        }
        let defaults = default_world();
        let Some(defaults) = defaults.as_object() else {
            return;
        };
        if !book.world.is_object() {
            book.world = Value::Object(Map::new());
        }
        if let Some(world) = book.world.as_object_mut() {
            for (key, value) in defaults {
                let empty = world.get(key).map(is_empty).unwrap_or(true);
                if empty {
                    world.insert(key.clone(), value.clone());
                }
            }
        }
    }

    fn world_map(&mut self) -> Option<&mut Map<String, Value>> {
        let id = self.book.clone();
        if !self.book_editable() {
            return None;
        }
        let book = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == id.as_ref())?;
        if !book.world.is_object() {
            book.world = Value::Object(Map::new());
        }
        book.world.as_object_mut()
    }

    pub fn world_read_only(&self) -> bool {
        !self.book_editable()
    }

    /// The effective catalog for display: the open ruleset's, over the defaults.
    pub fn world_view(&self) -> Value {
        let mut out = default_world();
        if let (Some(base), Some(world)) =
            (out.as_object_mut(), self.bound_world().as_object().cloned())
        {
            for (key, value) in world {
                if !is_empty(&value) {
                    base.insert(key, value);
                }
            }
        }
        out
    }

    pub fn world_list(&self, section: &str) -> Vec<String> {
        self.world_view()
            .get(section)
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Kinds of harm for the Kit's dropdowns: the world's list, plus any a template already
    /// uses so a saved value is never hidden.
    pub fn damage_tag_choices(&self) -> Vec<(String, String)> {
        let mut tags = self.world_list("damage_tags");
        if let Some(book) = self.open_book_doc() {
            for table in ["enemies", "items"] {
                for row in book.kit.table(table).values() {
                    for key in ["resist", "vuln"] {
                        if let Some(map) = row.get(key).and_then(Value::as_object) {
                            for tag in map.keys() {
                                if !tags.contains(tag) {
                                    tags.push(tag.clone());
                                }
                            }
                        }
                    }
                }
            }
        }
        tags.into_iter()
            .map(|tag| (tag.clone(), tag.replace('_', " ")))
            .collect()
    }

    /// The open ruleset's kit items, as (id, name) for pickers.
    pub fn kit_item_choices(&self) -> Vec<(String, String)> {
        self.open_book_doc()
            .map(|book| {
                book.kit
                    .table("items")
                    .iter()
                    .map(|(id, row)| {
                        let name = row.get("name").and_then(Value::as_str).unwrap_or(id);
                        (id.clone(), name.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn world_list_add(&mut self, section: &str, value: &str) {
        let value = value.trim().to_string();
        if value.is_empty() {
            return;
        }
        let lower = matches!(section, "surfaces" | "unlock_triggers" | "damage_tags");
        let value = if lower { value.to_lowercase() } else { value };
        let value = if section == "damage_tags" {
            value.replace(' ', "_")
        } else {
            value
        };
        let cap = if section == "npc_line_keys" {
            40
        } else if section == "statuses" {
            32
        } else {
            24
        };
        let value: String = value.chars().take(cap).collect();
        let Some(world) = self.world_map() else {
            return;
        };
        let list = world.entry(section).or_insert_with(|| json!([]));
        let Some(items) = list.as_array_mut() else {
            return;
        };
        if items.iter().any(|v| {
            v.as_str()
                .is_some_and(|have| have.eq_ignore_ascii_case(&value))
        }) {
            return;
        }
        items.push(json!(value));
        self.dirty = true;
    }

    pub fn world_list_remove(&mut self, section: &str, index: usize) {
        let Some(world) = self.world_map() else {
            return;
        };
        let Some(items) = world.get_mut(section).and_then(Value::as_array_mut) else {
            return;
        };
        if index < items.len() && items.len() > 1 {
            items.remove(index);
            self.dirty = true;
        }
    }

    /// A room in the climate the page is showing. The second room connects from the first.
    pub fn add_world_place(&mut self) {
        let (status, _, _) = self.world_test();
        let climate = if status.is_empty() {
            "fog".to_string()
        } else {
            status
        };
        let Some(world) = self.world_map() else {
            return;
        };
        let places = world.entry("places").or_insert_with(|| json!({}));
        let Some(places) = places.as_object_mut() else {
            return;
        };
        let (id, name) = if !places.contains_key("room") {
            ("room", "The room")
        } else if !places.contains_key("hall") {
            ("hall", "The hall")
        } else {
            return;
        };
        places.insert(id.into(), json!({ "name": name, "climate": climate }));
        if id == "hall" {
            if let Some(room) = places.get_mut("room").and_then(Value::as_object_mut) {
                let open = room
                    .get("connections")
                    .and_then(Value::as_array)
                    .is_none_or(|rows| rows.is_empty());
                if open {
                    room.insert("connections".into(), json!([{ "to": "hall" }]));
                }
            }
        }
        self.dirty = true;
        self.world_seed_label_drafts();
    }

    /// A named place of the author's own. Returns the id it was given.
    pub fn world_place_add(&mut self, name: &str) -> Option<String> {
        let stem = slug(name);
        if stem.is_empty() {
            return None;
        }
        let world = self.world_map()?;
        let places = world.entry("places").or_insert_with(|| json!({}));
        let places = places.as_object_mut()?;
        let mut id = stem.clone();
        let mut next = 2;
        while places.contains_key(&id) {
            id = format!("{stem}-{next}");
            next += 1;
        }
        places.insert(id.clone(), json!({ "name": name.trim() }));
        self.dirty = true;
        self.world_seed_label_drafts();
        Some(id)
    }

    /// Remove a place and every way that led to it.
    pub fn world_place_remove(&mut self, id: &str) {
        let Some(places) = self
            .world_map()
            .and_then(|world| world.get_mut("places"))
            .and_then(Value::as_object_mut)
        else {
            return;
        };
        if places.remove(id).is_none() {
            return;
        }
        for place in places.values_mut() {
            if let Some(ways) = place.get_mut("connections").and_then(Value::as_array_mut) {
                ways.retain(|way| way["to"] != *id && way != &json!(id));
            }
        }
        self.dirty = true;
    }

    /// A door from one stored place to another.
    pub fn set_world_place_link(&mut self, from: &str, to: &str) {
        if from.is_empty() || to.is_empty() || from == to {
            return;
        }
        let known = self
            .world_view()
            .get("places")
            .and_then(Value::as_object)
            .is_some_and(|places| places.contains_key(from) && places.contains_key(to));
        if !known {
            return;
        }
        self.world_row_set("places", from, "connections", json!([{ "to": to }]));
    }

    /// Ruleset places that sit in this climate.
    pub fn world_places_for(&self, climate: &str) -> Vec<(String, String)> {
        let world = self.world_view();
        let Some(map) = world.get("places").and_then(Value::as_object) else {
            return Vec::new();
        };
        let mut rows: Vec<(String, String)> = map
            .iter()
            .filter(|(_, row)| row.get("climate").and_then(Value::as_str) == Some(climate))
            .map(|(id, row)| {
                let name = row
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .unwrap_or(id);
                (id.clone(), name.to_string())
            })
            .collect();
        rows.sort();
        rows
    }

    /// Procedures that read this climate's modifiers or apply this condition.
    pub fn world_rules_for(&self, key: &str) -> Vec<(String, String)> {
        crate::procedure_ui::procedures(self)
            .into_iter()
            .filter(|row| reads_world(row, key))
            .filter_map(|row| {
                let id = row
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if id.is_empty() {
                    return None;
                }
                let label = row
                    .get("label")
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
                    .unwrap_or(&id)
                    .to_string();
                Some((id, label))
            })
            .collect()
    }

    pub fn world_row_add(&mut self, section: &str, name: &str) {
        let id = slug(name);
        if id.is_empty() {
            return;
        }
        let label: String = name.trim().chars().take(40).collect();
        let row = match section {
            "climates" => {
                json!({"label": label, "severity": 0, "vision": 0, "sanity": 0, "entry_heal": 0})
            }
            "clock_types" => {
                json!({"label": label, "attach": ["place"], "default_when": {"kind": "event"}})
            }
            _ => json!({"label": label, "params": []}),
        };
        let Some(world) = self.world_map() else {
            return;
        };
        let map = world.entry(section).or_insert_with(|| json!({}));
        let Some(map) = map.as_object_mut() else {
            return;
        };
        if map.contains_key(&id) {
            return;
        }
        map.insert(id, row);
        self.dirty = true;
        self.world_test_refresh();
    }

    pub fn world_row_remove(&mut self, section: &str, id: &str) {
        let Some(world) = self.world_map() else {
            return;
        };
        let Some(map) = world.get_mut(section).and_then(Value::as_object_mut) else {
            return;
        };
        if map.len() > 1 && map.remove(id).is_some() {
            self.dirty = true;
        }
        self.rules_numbers
            .retain(|key, _| !key.starts_with(&format!("world.{section}.{id}.")));
        self.world_test_refresh();
    }

    pub fn world_row_set(&mut self, section: &str, id: &str, field: &str, value: Value) {
        let Some(world) = self.world_map() else {
            return;
        };
        let Some(row) = world
            .get_mut(section)
            .and_then(Value::as_object_mut)
            .and_then(|map| map.get_mut(id))
            .and_then(Value::as_object_mut)
        else {
            return;
        };
        // A switch that is off is not written, as the engine reads it.
        if value == json!(false) {
            row.remove(field);
        } else {
            row.insert(field.into(), value);
        }
        self.dirty = true;
        self.world_test_refresh();
    }

    /// Turn one item in a row's list (`params`, `attach`) on or off.
    pub fn world_row_toggle(&mut self, section: &str, id: &str, field: &str, item: &str) {
        let Some(world) = self.world_map() else {
            return;
        };
        let Some(row) = world
            .get_mut(section)
            .and_then(Value::as_object_mut)
            .and_then(|map| map.get_mut(id))
            .and_then(Value::as_object_mut)
        else {
            return;
        };
        let list = row.entry(field).or_insert_with(|| json!([]));
        let Some(items) = list.as_array_mut() else {
            return;
        };
        if let Some(at) = items.iter().position(|v| v.as_str() == Some(item)) {
            items.remove(at);
        } else {
            items.push(json!(item));
        }
        self.dirty = true;
    }

    /// What a clock type starts on, as a trigger kind id.
    pub fn world_default_when(&mut self, id: &str, kind: &str) {
        let Some(world) = self.world_map() else {
            return;
        };
        let Some(row) = world
            .get_mut("clock_types")
            .and_then(Value::as_object_mut)
            .and_then(|map| map.get_mut(id))
            .and_then(Value::as_object_mut)
        else {
            return;
        };
        let when = row.entry("default_when").or_insert_with(|| json!({}));
        if let Some(when) = when.as_object_mut() {
            when.insert("kind".into(), json!(kind));
        }
        self.dirty = true;
    }
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

impl Studio {
    /// Put each row's name into its text box (and reset number boxes) so the World screen
    /// shows what is saved.
    pub fn world_seed_label_drafts(&mut self) {
        let world = self.world_view();
        for section in ["climates", "trigger_kinds", "clock_types", "clock_ops"] {
            let Some(map) = world.get(section).and_then(Value::as_object) else {
                continue;
            };
            for (id, row) in map {
                let label = row.get("label").and_then(Value::as_str).unwrap_or(id);
                self.drafts.insert(
                    format!("world.{section}.{id}.label"),
                    rune::TextEdit::new(label),
                );
            }
        }
        if let Some(map) = world.get("places").and_then(Value::as_object) {
            for (id, row) in map {
                let name = row
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .unwrap_or(id);
                self.drafts
                    .insert(format!("world.places.{id}.name"), rune::TextEdit::new(name));
            }
        }
    }

    /// Entering the World screen: show the effective catalog, with fresh boxes.
    pub fn world_enter(&mut self) {
        self.rules_numbers
            .retain(|key, _| !key.starts_with("world."));
        self.world_seed_defaults();
        self.world_seed_label_drafts();
        self.world_test_refresh();
    }

    /// The data family the World page shows.
    pub fn world_family(&self) -> String {
        let chosen = self
            .drafts
            .get(WORLD_FAMILY)
            .map(|edit| edit.text.as_str())
            .unwrap_or("");
        WORLD_FAMILIES
            .iter()
            .find(|(id, _)| *id == chosen)
            .map_or("climates", |(id, _)| *id)
            .to_string()
    }

    /// The place being tried: its own climate, a weather layer over it, and a held light.
    /// Never mutates the ruleset or a scenario.
    pub fn world_test(&self) -> (String, String, i64) {
        let text = |key: &str| {
            self.drafts
                .get(key)
                .map(|edit| edit.text.clone())
                .unwrap_or_default()
        };
        let world = self.world_view();
        let climates = world.get("climates").and_then(Value::as_object);
        let mut status = text(TEST_STATUS);
        if climates.is_none_or(|map| !map.contains_key(&status)) {
            status = climates
                .map(|map| {
                    if map.contains_key("darkness") {
                        "darkness".to_string()
                    } else {
                        map.keys().next().cloned().unwrap_or_default()
                    }
                })
                .unwrap_or_default();
        }
        let weather = text(TEST_WEATHER);
        let weather = if climates
            .and_then(|map| map.get(&weather))
            .is_some_and(is_weather)
        {
            weather
        } else {
            String::new()
        };
        let held = text(TEST_HELD).parse::<i64>().unwrap_or(0).clamp(0, 9);
        (status, weather, held)
    }

    /// Change one input of the test and read the place again.
    pub fn world_test_set(&mut self, field: &str, value: &str) {
        if field == "item" {
            let light = self.kit_item_light(value).unwrap_or(0);
            self.set_draft(TEST_ITEM, value);
            self.set_draft(TEST_HELD, &light.to_string());
            self.world_test_refresh();
            return;
        }
        let key = match field {
            "status" => TEST_STATUS,
            "weather" => TEST_WEATHER,
            _ => TEST_HELD,
        };
        if field == "held" {
            self.set_draft(TEST_ITEM, "");
        }
        self.set_draft(key, value);
        self.world_test_refresh();
    }

    /// The held kit item the test is using, when the author picked one by name.
    pub fn world_test_item(&self) -> String {
        self.drafts
            .get(TEST_ITEM)
            .map(|edit| edit.text.clone())
            .unwrap_or_default()
    }

    fn kit_item_light(&self, id: &str) -> Option<i64> {
        let light = self
            .open_book_doc()?
            .kit
            .table("items")
            .get(id)?
            .get("light")
            .and_then(|value| value.as_i64())
            .unwrap_or(0);
        (light > 0).then_some(light)
    }

    /// Ask the engine what the place plays at. Runs when an input or the catalogue changes,
    /// never while drawing.
    pub fn world_test_refresh(&mut self) {
        if self.open_book_doc().is_none() {
            return;
        }
        let (status, weather, held) = self.world_test();
        if status.is_empty() {
            self.drafts.remove(TEST_READING);
            return;
        }
        let request = json!({
            "world": self.world_view(),
            "status": status,
            "weather": if weather.is_empty() { json!([]) } else { json!([weather]) },
            "held": held,
        });
        self.world_light
            .request(request, |request| crate::catalog::light_reading(&request));
    }

    /// Take the engine's answer when it lands (called from the app's poll). True when the
    /// page has something new to draw.
    pub fn world_test_poll(&mut self) -> bool {
        let Some(answer) = self.world_light.take() else {
            return false;
        };
        let stored = match answer {
            Ok(reading) => json!({ "ok": reading }),
            Err(error) => json!({ "error": error }),
        };
        self.drafts.insert(
            TEST_READING.into(),
            rune::TextEdit::new(&stored.to_string()),
        );
        true
    }

    /// Wait for the newest request (tests, and anything that needs the answer now).
    #[cfg(test)]
    pub fn world_test_settle(&mut self) {
        for _ in 0..400 {
            if !self.world_light.is_pending() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        self.world_test_poll();
    }

    /// The engine's last reading of the test place, or its refusal.
    pub fn world_test_reading(&self) -> Option<Result<Value, String>> {
        let stored: Value = serde_json::from_str(&self.drafts.get(TEST_READING)?.text).ok()?;
        match stored.get("ok") {
            Some(reading) => Some(Ok(reading.clone())),
            None => Some(Err(stored
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("The engine could not read this place.")
                .to_string())),
        }
    }

    /// Where a climate is used: each scenario on this ruleset, with the places that sit in it.
    pub fn climate_uses(&self, climate: &str) -> Vec<(String, String, Vec<String>)> {
        let Some(book) = self.book.as_deref() else {
            return Vec::new();
        };
        let forked = self
            .open_book_doc()
            .map(|book| book.forked_from.clone())
            .unwrap_or_default();
        self.scenarios
            .iter()
            .filter(|scene| {
                scene.ruleset == book || (!forked.is_empty() && scene.ruleset == forked)
            })
            .filter_map(|scene| {
                let places: Vec<String> = scene
                    .places
                    .iter()
                    .filter(|place| place.climate == climate)
                    .map(|place| {
                        if place.name.is_empty() {
                            place.id.clone()
                        } else {
                            place.name.clone()
                        }
                    })
                    .collect();
                (!places.is_empty()).then(|| (scene.id.clone(), scene.title.clone(), places))
            })
            .collect()
    }

    /// Clock beats that set this climate, including a place whose own climate is different.
    pub fn climate_beats(&self, climate: &str) -> Vec<ClimateBeat> {
        let Some(book) = self.book.as_deref() else {
            return Vec::new();
        };
        let forked = self
            .open_book_doc()
            .map(|book| book.forked_from.clone())
            .unwrap_or_default();
        let mut beats = Vec::new();
        for scene in &self.scenarios {
            if scene.ruleset != book && (forked.is_empty() || scene.ruleset != forked) {
                continue;
            }
            for place in &scene.places {
                for (index, beat) in place.clock.iter().enumerate() {
                    if beat.climate != climate {
                        continue;
                    }
                    beats.push(ClimateBeat {
                        scenario: scene.id.clone(),
                        place: place.id.clone(),
                        place_name: if place.name.is_empty() {
                            place.id.clone()
                        } else {
                            place.name.clone()
                        },
                        index,
                        after_round: beat.after_round.clone(),
                        verb: beat.verb.clone(),
                        place_climate: place.climate.clone(),
                    });
                }
            }
        }
        beats
    }
}

/// One scenario beat that applies a shared climate over a place's own schedule.
pub struct ClimateBeat {
    pub scenario: String,
    pub place: String,
    pub place_name: String,
    pub index: usize,
    pub after_round: String,
    pub verb: String,
    pub place_climate: String,
}

/// The data families of the World page, in reading order: the rows a scenario draws on.
pub const WORLD_FAMILIES: &[(&str, &str)] = &[
    ("climates", "Climates"),
    ("statuses", "Conditions"),
    ("damage_tags", "Tags"),
    ("surfaces", "Surfaces"),
    ("unlock_triggers", "Unlocks"),
    ("npc_line_keys", "Dialogue"),
    ("trigger_kinds", "Events"),
    ("clock_types", "Clock types"),
    ("clock_ops", "Operations"),
];

pub(crate) const WORLD_FAMILY: &str = "@world.family";
const TEST_STATUS: &str = "@world.test.status";
const TEST_WEATHER: &str = "@world.test.weather";
const TEST_HELD: &str = "@world.test.held";
const TEST_ITEM: &str = "@world.test.item";
const TEST_READING: &str = "@world.test.reading";

fn is_weather(row: &Value) -> bool {
    row.get("weather").and_then(Value::as_bool).unwrap_or(false)
}

/// A procedure reads a climate when it names that resource, or a condition when it applies it.
fn reads_world(value: &Value, key: &str) -> bool {
    match value {
        Value::Object(map) => {
            let reference = map.get("ref").and_then(Value::as_str).unwrap_or("");
            if reference == format!("resource.{key}")
                || reference == format!("resource.{key}-vision")
                || reference == format!("resource.{key}-sanity")
            {
                return true;
            }
            if map.get("op").and_then(Value::as_str) == Some("condition")
                && map.get("id").and_then(Value::as_str) == Some(key)
            {
                return true;
            }
            map.values().any(|child| reads_world(child, key))
        }
        Value::Array(rows) => rows.iter().any(|child| reads_world(child, key)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editable() -> Studio {
        let mut s = Studio::sample();
        s.duplicate_ruleset("dicebound");
        s.show_world();
        s
    }

    fn world(s: &Studio) -> Value {
        s.open_book_doc().expect("open").world.clone()
    }

    #[test]
    fn a_copy_shows_and_keeps_the_effective_catalog() {
        let s = editable();
        let w = world(&s);
        assert!(
            w["climates"]
                .as_object()
                .is_some_and(|m| m.contains_key("fog"))
        );
        assert!(w["statuses"].as_array().is_some_and(|a| !a.is_empty()));
        assert!(
            w["trigger_kinds"]["status_tick"]["params"]
                .as_array()
                .is_some()
        );
    }

    #[test]
    fn typed_edits_change_the_catalog() {
        let mut s = editable();
        s.world_row_add("climates", "Blizzard");
        s.world_row_set("climates", "blizzard", "severity", json!(2));
        s.world_row_set("climates", "blizzard", "weather", json!(true));
        s.world_list_add("statuses", "Frozen");
        s.world_list_add("statuses", "frozen");
        s.world_row_toggle("clock_ops", "note", "params", "text");
        s.world_row_toggle("clock_types", "place", "attach", "npc");
        s.world_default_when("place", "event");
        let w = world(&s);
        assert_eq!(w["climates"]["blizzard"]["severity"], 2);
        assert_eq!(w["climates"]["blizzard"]["weather"], true);
        let frozen = w["statuses"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| *v == "Frozen")
            .count();
        assert_eq!(frozen, 1, "a repeat is not added");
        assert_eq!(w["clock_ops"]["note"]["params"], json!([]));
        assert!(
            w["clock_types"]["place"]["attach"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "npc")
        );
        assert_eq!(w["clock_types"]["place"]["default_when"]["kind"], "event");
        assert!(s.status_choices().iter().any(|(id, _)| id == "Frozen"));
        s.world_row_set("climates", "blizzard", "weather", json!(false));
        assert!(world(&s)["climates"]["blizzard"].get("weather").is_none());
        s.world_row_remove("climates", "blizzard");
        assert!(world(&s)["climates"].get("blizzard").is_none());
        assert!(s.dirty);
    }

    #[test]
    fn a_catalog_ruleset_is_read_only() {
        let mut s = Studio::sample();
        s.open_rules_book("dicebound");
        s.show_world();
        let before = world(&s);
        s.world_list_add("statuses", "Frozen");
        s.world_row_add("climates", "Blizzard");
        assert_eq!(before, world(&s));
        assert!(s.world_read_only());
    }
}
