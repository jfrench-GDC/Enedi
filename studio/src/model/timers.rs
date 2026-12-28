//! The layers, clocks, and triggers of a scene.

use super::*;

impl Studio {
    pub fn add_clock(&mut self) {
        self.commit_selection();
        let Selection::Place(id) = self.selection.clone() else {
            return;
        };
        if let Some(place) = self
            .open_scenario_mut()
            .and_then(|scene| scene.places.iter_mut().find(|place| place.id == id))
        {
            let after = (place.clock.len() + 1).to_string();
            place.clock.push(ClockBeat {
                after_round: after,
                verb: "note".into(),
                ..Default::default()
            });
        }
        self.load_fields();
    }

    pub fn remove_clock(&mut self, index: usize) {
        self.commit_selection();
        let Selection::Place(id) = self.selection.clone() else {
            return;
        };
        if let Some(place) = self
            .open_scenario_mut()
            .and_then(|scene| scene.places.iter_mut().find(|place| place.id == id))
        {
            if index < place.clock.len() {
                place.clock.remove(index);
            }
        }
        self.load_fields();
    }

    pub fn add_item_clock(&mut self) {
        self.commit_selection();
        let Selection::Item(id) = self.selection.clone() else {
            return;
        };
        if let Some(item) = self
            .open_scenario_mut()
            .and_then(|scene| scene.items.iter_mut().find(|item| item.id == id))
        {
            let n = item.clocks.len() + 1;
            item.clocks.push(serde_json::json!({
                "id": format!("clock-{n}"),
                "type": "item",
                "shape": "progress",
                "label": "Edge",
                "when": { "kind": "item_use" },
                "maximum": 6,
                "current": 0,
                "on_fill": { "op": "break_item", "text": "" },
            }));
        }
        self.load_fields();
    }

    pub fn remove_item_clock(&mut self, index: usize) {
        self.commit_selection();
        let Selection::Item(id) = self.selection.clone() else {
            return;
        };
        if let Some(item) = self
            .open_scenario_mut()
            .and_then(|scene| scene.items.iter_mut().find(|item| item.id == id))
        {
            if index < item.clocks.len() {
                item.clocks.remove(index);
            }
        }
        self.load_fields();
    }

    /// Add an on/off cue to the primary ambience bed (`"ambience"`) or one layer (`"layer.{index}"`).
    pub fn add_bed_trigger(&mut self, bed: &str) {
        self.commit_selection();
        let Selection::Place(id) = self.selection.clone() else {
            return;
        };
        if let Some(place) = self
            .open_scenario_mut()
            .and_then(|scene| scene.places.iter_mut().find(|place| place.id == id))
        {
            let trigger = BedTrigger {
                state: "on".into(),
                fade: "in".into(),
                ..Default::default()
            };
            if bed == "ambience" {
                place.ambience_triggers.push(trigger);
            } else if let Some(index) = layer_bed_index(bed) {
                if let Some(layer) = place.layers.get_mut(index) {
                    layer.triggers.push(trigger);
                }
            }
        }
        self.load_fields();
    }

    pub fn remove_bed_trigger(&mut self, bed: &str, index: usize) {
        self.commit_selection();
        let Selection::Place(id) = self.selection.clone() else {
            return;
        };
        if let Some(place) = self
            .open_scenario_mut()
            .and_then(|scene| scene.places.iter_mut().find(|place| place.id == id))
        {
            if bed == "ambience" {
                if index < place.ambience_triggers.len() {
                    place.ambience_triggers.remove(index);
                }
            } else if let Some(layer_index) = layer_bed_index(bed) {
                if let Some(layer) = place.layers.get_mut(layer_index) {
                    if index < layer.triggers.len() {
                        layer.triggers.remove(index);
                    }
                }
            }
        }
        self.load_fields();
    }
}
