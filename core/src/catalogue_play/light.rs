//! How bright a place is: its own light, its weather and what is burning there.

use serde_json::{json, Value};

use super::value::{raw_text, rows, text, truthy, whole};

/// The brightness ladder of one ruleset.
pub(crate) struct Tables {
    severity: Vec<(String, i64)>,
    sanity: Vec<(String, i64)>,
    vision: Vec<(String, i64)>,
}

/// A step of the ladder, by name, and what a round on it does to Sanity.
pub(super) struct Rung {
    pub name: String,
    pub light: i64,
    pub toll: i64,
}

impl Rung {
    /// What the written rules call this step's toll.
    pub fn id(&self) -> String {
        let mut out = String::from("sanity_");
        for letter in self.name.to_lowercase().chars() {
            if letter.is_ascii_alphanumeric() || letter == '_' {
                out.push(letter);
            } else if !out.ends_with('\0') {
                out.push('\0');
            }
        }
        out.replace('\0', "_")
    }
}

fn table(value: &Value) -> Option<Vec<(String, i64)>> {
    Some(
        value
            .as_object()?
            .iter()
            .map(|(key, row)| (key.clone(), whole(row)))
            .collect(),
    )
}

fn at(table: &[(String, i64)], key: &str) -> Option<i64> {
    table.iter().find(|row| row.0 == key).map(|row| row.1)
}

fn plain(status: &str) -> String {
    status.trim().to_lowercase()
}

impl Tables {
    /// The ruleset's own numbers, or those of its world's climates.
    pub fn of(profile: &Value) -> Self {
        let rules = &profile["rules"];
        let climates = profile["world"]["climates"].as_object();
        let column = |key: &str| -> Vec<(String, i64)> {
            climates
                .into_iter()
                .flatten()
                .map(|(id, row)| (id.clone(), whole(&row[key])))
                .collect()
        };
        let mut severity: Vec<_> = column("severity")
            .into_iter()
            .filter(|(id, value)| id != "lit" && *value >= 0)
            .collect();
        if severity.is_empty() {
            severity = vec![("darkness".into(), 2), ("fog".into(), 1), ("dim".into(), 0)];
        }
        Self {
            severity: table(&rules["env_severity"]).unwrap_or(severity),
            sanity: table(&rules["env_sanity"]).unwrap_or_else(|| column("sanity")),
            vision: table(&rules["env_vision"]).unwrap_or_else(|| column("vision")),
        }
    }

    /// Brightest first. A lit place leads, and the last of two on one step names it.
    pub(super) fn rungs(&self) -> Vec<Rung> {
        let rung = |name: &str, light| Rung {
            name: name.into(),
            light,
            toll: at(&self.sanity, name).unwrap_or(0),
        };
        let mut steps: Vec<i64> = self.severity.iter().map(|row| -row.1).collect();
        steps.sort_unstable_by(|a, b| b.cmp(a));
        steps.dedup();
        let mut out = vec![rung("lit", self.value("lit").unwrap_or(1))];
        for light in steps {
            if let Some(row) = self.severity.iter().rev().find(|row| -row.1 == light) {
                out.push(rung(&row.0, light));
            }
        }
        out
    }

    fn value(&self, status: &str) -> Option<i64> {
        let status = plain(status);
        if status == "lit" {
            let least = self.severity.iter().map(|row| row.1).min().unwrap_or(0);
            return Some(1 - least);
        }
        at(&self.severity, &status).map(|rank| -rank)
    }

    /// How bright a place must be to count as lit. A place with no climate stands
    /// at 0, and a ladder with no step there must not make it lit.
    fn lit_at(&self) -> i64 {
        self.value("lit").filter(|lit| *lit != 0).unwrap_or(1)
    }

    fn layers(status: &str, weather: &[String]) -> Vec<String> {
        let status = plain(status);
        weather
            .iter()
            .map(|layer| plain(layer))
            .filter(|layer| !layer.is_empty() && !(*layer == status && status == "fog"))
            .collect()
    }

    fn place(&self, status: &str, weather: &[String]) -> i64 {
        let mut total = self.value(status).unwrap_or(0);
        let layers = Self::layers(status, weather);
        if !layers.is_empty() {
            total = total.min(0);
        }
        for layer in layers {
            total += self.value(&layer).unwrap_or(0).min(0);
        }
        total
    }

    fn level(&self, place: i64, added: i64) -> String {
        if place >= self.lit_at() {
            return "lit".into();
        }
        // The last rung wins when two share a rank.
        let named = |light: i64| self.severity.iter().rev().find(|row| -row.1 == light);
        let floor = self.severity.iter().map(|row| -row.1).min().unwrap_or(0);
        let top = self.severity.iter().map(|row| -row.1).max().unwrap_or(0);
        let mut total = (place + added.max(0)).min(top).max(floor);
        while named(total).is_none() && total < top {
            total += 1;
        }
        named(total).map_or_else(|| "dim".into(), |row| row.0.clone())
    }

    pub fn effective(&self, status: &str, added: i64, weather: &[String]) -> String {
        self.level(self.place(status, weather), added)
    }

    /// What a round spent here does to Sanity.
    pub fn sanity_toll(&self, status: &str, added: i64, weather: &[String]) -> i64 {
        at(&self.sanity, &self.effective(status, added, weather)).unwrap_or(0)
    }

    /// How much harder this place makes it to see.
    pub fn vision_shift(&self, status: &str, added: i64, weather: &[String]) -> i64 {
        at(&self.vision, &self.effective(status, added, weather)).unwrap_or(0)
    }

    /// The numbers a game's own rules read a place's light from.
    pub fn seeds(&self, status: &str, weather: &[String]) -> Vec<(&'static str, i64)> {
        let layers = Self::layers(status, weather);
        let dimmed = |layer: &String| self.value(layer).unwrap_or(0).min(0);
        let rungs = || self.severity.iter().map(|row| -row.1);
        vec![
            ("base_light", self.value(status).unwrap_or(0)),
            ("weather_light", layers.iter().map(dimmed).sum()),
            ("has_weather", i64::from(!layers.is_empty())),
            ("lit_at", self.lit_at()),
            ("light_floor", rungs().min().unwrap_or(0)),
            ("light_top", rungs().max().unwrap_or(0)),
        ]
    }

    /// What stepping into a lit place gives back.
    pub fn entry_heal(&self, status: &str, amount: Option<i64>, weather: &[String]) -> i64 {
        if plain(status) != "lit" || self.effective(status, 0, weather) != "lit" {
            return 0;
        }
        amount.unwrap_or(1)
    }

    /// The place's light and everything that was added up to reach it.
    pub fn reading(&self, status: &str, sources: &[Value], weather: &[String]) -> Value {
        let status = plain(status);
        let base = self.value(&status);
        let layers = Self::layers(&status, weather);
        let mut parts = Vec::new();
        if let Some(base) = base {
            parts.push(if !layers.is_empty() && base > 0 {
                json!({"label": status, "light": 0, "note": "smothered"})
            } else {
                json!({"label": status, "light": base})
            });
        }
        for layer in &layers {
            parts.push(json!({"label": layer, "light": self.value(layer).unwrap_or(0).min(0)}));
        }
        let place = self.place(&status, &layers);
        let shining: Vec<&Value> = sources
            .iter()
            .filter(|row| whole(&row["light"]) > 0)
            .collect();
        let burning = |row: &Value| row["lit"] != json!(false);
        let brightest = |only: &dyn Fn(&Value) -> bool| {
            let mut best: Option<usize> = None;
            for (index, row) in shining.iter().enumerate().filter(|(_, row)| only(row)) {
                if best.is_none_or(|at| whole(&row["light"]) > whole(&shining[at]["light"])) {
                    best = Some(index);
                }
            }
            best
        };
        let room = brightest(&|row| !truthy(&row["held"]) && burning(row));
        for (index, row) in shining.iter().enumerate() {
            let name = raw_text(&row["name"]);
            let mut part = json!({
                "label": if name.is_empty() { "light" } else { &name },
                "light": whole(&row["light"]), "held": truthy(&row["held"]),
            });
            let note = if !burning(row) {
                "unlit"
            } else if !truthy(&row["held"]) && room != Some(index) {
                "outshone"
            } else {
                ""
            };
            if !note.is_empty() {
                part["light"] = json!(0);
                part["note"] = json!(note);
            }
            parts.push(part);
        }
        let added = added(sources);
        let known = base.is_some() || !layers.is_empty();
        json!({
            "status": status, "weather": layers, "base": base,
            "place": known.then_some(place), "sources": shining,
            "source": brightest(&|_| true).map(|at| shining[at].clone()),
            "added": added, "parts": parts,
            "light": known.then_some(place + added),
            "level": if known { self.level(place, added) } else { String::new() },
        })
    }
}

/// Every lit source in a hand, plus the strongest one burning in the room.
pub(crate) fn added(sources: &[Value]) -> i64 {
    let mut held = 0;
    let mut room = 0;
    for source in sources.iter().filter(|row| row["lit"] != json!(false)) {
        let light = whole(&source["light"]).max(0);
        if truthy(&source["held"]) {
            held += light;
        } else {
            room = room.max(light);
        }
    }
    held + room
}

pub(crate) fn weather_of(place: &Value) -> Vec<String> {
    rows(&place["weather"])
        .iter()
        .map(|layer| text(layer).to_lowercase())
        .filter(|layer| !layer.is_empty())
        .collect()
}
