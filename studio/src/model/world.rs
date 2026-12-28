//! The choices the World page offers for clocks, triggers, and rolls.

use super::*;

impl Studio {
    /// World catalog for the open ruleset, or the scenario's bound ruleset.
    pub fn bound_world(&self) -> serde_json::Value {
        if let Some(book) = self.open_book_doc() {
            if book.world.is_object() {
                return book.world.clone();
            }
        }
        let ruleset = self
            .open_scenario()
            .map(|scene| scene.ruleset.as_str())
            .unwrap_or("");
        self.books
            .iter()
            .find(|book| book.id == ruleset)
            .map(|book| book.world.clone())
            .unwrap_or_else(|| serde_json::json!({}))
    }

    pub fn world_climate_choices(&self) -> Vec<(String, String)> {
        let mut rows = vec![("".into(), "None".into())];
        let world = self.bound_world();
        let climates = world.get("climates").and_then(|v| v.as_object());
        if let Some(map) = climates {
            for (id, row) in map {
                let label = row
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id.as_str());
                rows.push((id.clone(), label.to_string()));
            }
        } else {
            for (id, label) in [
                ("lit", "Lit"),
                ("dim", "Dim"),
                ("fog", "Fog"),
                ("darkness", "Darkness"),
                ("pitch", "Pitch black"),
            ] {
                rows.push((id.into(), label.into()));
            }
        }
        rows
    }

    pub fn world_surface_choices(&self) -> Vec<(String, String)> {
        let mut rows = vec![("".into(), "None".into())];
        let world = self.bound_world();
        let surfaces = world
            .get("surfaces")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_else(|| {
                ["wood", "stone", "gravel", "leaves", "mud"]
                    .into_iter()
                    .map(|s| serde_json::Value::String(s.into()))
                    .collect()
            });
        for value in surfaces {
            if let Some(id) = value.as_str() {
                let label = {
                    let mut chars = id.chars();
                    match chars.next() {
                        Some(c) => format!("{}{}", c.to_uppercase(), chars.as_str()),
                        None => id.to_string(),
                    }
                };
                rows.push((id.to_string(), label));
            }
        }
        rows
    }

    pub fn world_clock_ops(&self) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        let world = self.bound_world();
        if let Some(map) = world.get("clock_ops").and_then(|v| v.as_object()) {
            for (id, row) in map {
                let label = row
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id.as_str());
                rows.push((id.clone(), label.to_string()));
            }
        }
        if rows.is_empty() {
            for (id, label) in [
                ("note", "Note"),
                ("cast_off", "Cast off"),
                ("close_in", "Close in"),
                ("draw", "Draw"),
                ("climate", "Set climate"),
                ("break_item", "Break item"),
                ("unlock_ability", "Unlock ability"),
                ("status", "Apply status"),
                ("emit_event", "Emit event"),
                ("effect", "Run effects"),
            ] {
                rows.push((id.into(), label.into()));
            }
        }
        rows
    }

    pub fn world_trigger_kinds(&self) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        let world = self.bound_world();
        if let Some(map) = world.get("trigger_kinds").and_then(|v| v.as_object()) {
            for (id, row) in map {
                let label = row
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id.as_str());
                rows.push((id.clone(), label.to_string()));
            }
        }
        if rows.is_empty() {
            for (id, label) in [
                ("place_round", "Place round"),
                ("combat_round", "Combat round"),
                ("item_use", "Item used"),
                ("move", "Moved"),
                ("status_tick", "Status tick"),
                ("stat_below", "Stat below"),
                ("event", "Named event"),
                ("manual", "Manual"),
            ] {
                rows.push((id.into(), label.into()));
            }
        }
        rows
    }

    pub fn world_clock_op_params(&self, op: &str) -> Vec<String> {
        let world = self.bound_world();
        world
            .get("clock_ops")
            .and_then(|v| v.get(op))
            .and_then(|v| v.get("params"))
            .and_then(|v| v.as_array())
            .map(|rows| {
                rows.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn world_trigger_params(&self, kind: &str) -> Vec<String> {
        let world = self.bound_world();
        world
            .get("trigger_kinds")
            .and_then(|v| v.get(kind))
            .and_then(|v| v.get("params"))
            .and_then(|v| v.as_array())
            .map(|rows| {
                rows.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn world_clock_types_for(&self, attach: &str) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        let world = self.bound_world();
        if let Some(map) = world.get("clock_types").and_then(|v| v.as_object()) {
            for (id, row) in map {
                let ok = row
                    .get("attach")
                    .and_then(|v| v.as_array())
                    .map(|list| {
                        list.iter()
                            .any(|v| v.as_str() == Some(attach) || v.as_str() == Some("world"))
                    })
                    .unwrap_or(true);
                if !ok {
                    continue;
                }
                let label = row
                    .get("label")
                    .and_then(|v| v.as_str())
                    .unwrap_or(id.as_str());
                rows.push((id.clone(), label.to_string()));
            }
        }
        if rows.is_empty() {
            rows.push((attach.into(), attach.to_string()));
        }
        rows
    }

    pub fn encounter_choices(&self) -> Vec<(String, String)> {
        let mut rows = vec![("".into(), "None".into())];
        if let Some(scene) = self.open_scenario() {
            for threat in &scene.threats {
                let label = if threat.name.trim().is_empty() {
                    threat.id.clone()
                } else {
                    format!("{} · {}", threat.name, threat.id)
                };
                rows.push((threat.id.clone(), label));
            }
        }
        rows
    }

    /// The open scenario's items by id. An authored id with no item stays listed
    /// as missing so the author can see it and pick a real one.
    pub fn item_id_choices(&self, current: &str) -> Vec<(String, String)> {
        let mut rows = vec![("".into(), "None".into())];
        if let Some(scene) = self.open_scenario() {
            for item in &scene.items {
                let label = if item.name.trim().is_empty() {
                    item.id.clone()
                } else {
                    format!("{} · {}", item.name, item.id)
                };
                rows.push((item.id.clone(), label));
            }
        }
        let current = current.trim();
        if !current.is_empty() && !rows.iter().any(|(id, _)| id == current) {
            rows.push((current.to_string(), format!("{current} (missing item)")));
        }
        rows
    }

    pub fn place_id_choices(&self) -> Vec<(String, String)> {
        let mut rows = vec![("".into(), "Any".into())];
        if let Some(scene) = self.open_scenario() {
            for place in &scene.places {
                let label = if place.name.trim().is_empty() {
                    place.id.clone()
                } else {
                    format!("{} · {}", place.name, place.id)
                };
                rows.push((place.id.clone(), label));
            }
        }
        rows
    }

    /// Conditions the bound ruleset's world defines (the defaults when it has none).
    pub fn status_choices(&self) -> Vec<(String, String)> {
        let mut rows: Vec<(String, String)> = vec![("".into(), "None".into())];
        let listed: Vec<String> = self
            .bound_world()
            .get("statuses")
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .filter(|items: &Vec<String>| !items.is_empty())
            .unwrap_or_else(|| {
                crate::world_edit::default_world()["statuses"]
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default()
            });
        rows.extend(listed.into_iter().map(|name| (name.clone(), name)));
        rows
    }

    pub fn chance_choices() -> Vec<(String, String)> {
        vec![
            ("".into(), "Always".into()),
            ("0.25".into(), "25%".into()),
            ("0.5".into(), "50% · coin flip".into()),
            ("0.75".into(), "75%".into()),
            ("0.1".into(), "10% · rare".into()),
        ]
    }

    pub fn shape_choices() -> Vec<(String, String)> {
        vec![
            ("schedule".into(), "Schedule (after N ticks)".into()),
            ("progress".into(), "Progress (fill meter)".into()),
        ]
    }

    pub fn visibility_choices() -> Vec<(String, String)> {
        vec![
            ("gm".into(), "GM only".into()),
            ("player".into(), "Player".into()),
            ("hidden".into(), "Hidden".into()),
        ]
    }

    pub fn stat_choices() -> Vec<(String, String)> {
        vec![
            ("hp".into(), "HP".into()),
            ("max_hp".into(), "Max HP".into()),
            ("sanity".into(), "Sanity".into()),
            ("stress".into(), "Stress".into()),
        ]
    }

    pub fn who_choices() -> Vec<(String, String)> {
        vec![
            ("self".into(), "Self".into()),
            ("owner".into(), "Owner".into()),
            ("actor".into(), "Actor".into()),
            ("target".into(), "Target".into()),
        ]
    }

    pub fn role_choices() -> Vec<(String, String)> {
        vec![
            ("".into(), "Any".into()),
            ("taken".into(), "Hits taken".into()),
            ("dealt".into(), "Hits dealt".into()),
        ]
    }

    pub fn compare_choices() -> Vec<(String, String)> {
        vec![
            ("gte".into(), "At least (≥)".into()),
            ("gt".into(), "More than (>)".into()),
            ("eq".into(), "Exactly (=)".into()),
        ]
    }
}
