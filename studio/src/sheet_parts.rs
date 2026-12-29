//! Edit one part of a character sheet without writing JSON.
//!
//! A sheet field that holds a table of scores, a list of words or a set of dice
//! opens as plain inputs, and goes back as the same kind of value. The fields a
//! new character starts with are those of a premade the ruleset ships.

use serde_json::{Map, Value, json};

use crate::model::{Book, Sheet, SheetField, Studio};
use rune_kit::{Button, ButtonVariant, Kit};

const BLANK: &str = "blank";

/// How one field is shown.
#[derive(Debug, PartialEq)]
pub enum Parts {
    /// One value, typed as it reads.
    Plain,
    /// Named values: skills, characteristics, saves.
    Named(Vec<(String, String)>),
    /// Words, one on each line.
    Lines(String),
    /// Each die's faces, written as `Brawn 1, Finesse 2, blank`.
    Dice(Vec<(String, String)>),
    /// Anything else stays JSON.
    Json,
}

pub fn parts(field: &SheetField) -> Parts {
    let Ok(value) = serde_json::from_str::<Value>(&field.value) else {
        return Parts::Plain;
    };
    match &value {
        Value::Object(map) if map.values().all(is_scalar) => Parts::Named(
            map.iter()
                .map(|(name, value)| (name.clone(), plain(value)))
                .collect(),
        ),
        Value::Array(rows) if rows.iter().all(Value::is_string) => Parts::Lines(
            rows.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        Value::Array(rows) if !rows.is_empty() && rows.iter().all(is_die) => Parts::Dice(
            rows.iter()
                .map(|die| (plain(&die["id"]), faces(&die["faces"])))
                .collect(),
        ),
        Value::Array(_) | Value::Object(_) => Parts::Json,
        _ => Parts::Plain,
    }
}

/// The drafts one field opens as: `(key, text)`.
pub fn drafts(field: &SheetField) -> Vec<(String, String)> {
    let base = format!("sheet.{}", field.key);
    match parts(field) {
        Parts::Named(rows) | Parts::Dice(rows) => rows
            .into_iter()
            .map(|(name, text)| (format!("{base}.={name}"), text))
            .chain([(format!("{base}.+"), String::new())])
            .collect(),
        Parts::Lines(text) => vec![(base, text)],
        Parts::Plain | Parts::Json => vec![(base, field.value.clone())],
    }
}

/// The field's value after its drafts changed. `get` answers for a draft key.
/// A score that is not a number yet keeps the number it had.
pub fn written(field: &SheetField, get: impl Fn(&str) -> Option<String>) -> String {
    let base = format!("sheet.{}", field.key);
    let whole = |value: Value| serde_json::to_string_pretty(&value).unwrap_or_default();
    match parts(field) {
        Parts::Plain | Parts::Json => get(&base).unwrap_or_else(|| field.value.clone()),
        Parts::Lines(old) => {
            let text = get(&base).unwrap_or(old);
            whole(json!(
                text.lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .collect::<Vec<_>>()
            ))
        }
        Parts::Named(_) => {
            let mut map: Map<String, Value> =
                serde_json::from_str(&field.value).unwrap_or_default();
            for (name, value) in &mut map {
                if let Some(text) = get(&format!("{base}.={name}")) {
                    *value = like(value, &text);
                }
            }
            whole(Value::Object(map))
        }
        Parts::Dice(_) => {
            let mut dice: Value = serde_json::from_str(&field.value).unwrap_or_default();
            for die in dice.as_array_mut().into_iter().flatten() {
                let draft = get(&format!("{base}.={}", plain(&die["id"])));
                if let Some(faces) = draft.as_deref().and_then(read_faces) {
                    die["faces"] = faces;
                }
            }
            whole(dice)
        }
    }
}

/// Add `Name: value` to a named field.
pub fn with_entry(field: &SheetField, text: &str) -> Result<String, String> {
    let (name, value) = text
        .rsplit_once(':')
        .map(|(name, value)| (name.trim(), value.trim()))
        .filter(|(name, value)| !name.is_empty() && !value.is_empty())
        .ok_or("Write it as a name, a colon and a value, such as Stealth: 40.")?;
    let mut map: Map<String, Value> = serde_json::from_str(&field.value).unwrap_or_default();
    if map.contains_key(name) {
        return Err(format!("{name} is already there."));
    }
    let kind = map.values().next().cloned().unwrap_or(json!(0));
    let value = match value.parse::<i64>() {
        Ok(number) if !kind.is_string() => json!(number),
        _ if kind.is_number() => return Err(format!("{name} needs a number.")),
        _ => json!(value),
    };
    map.insert(name.to_string(), value);
    Ok(serde_json::to_string_pretty(&map).unwrap_or_default())
}

pub fn without_entry(field: &SheetField, name: &str) -> String {
    let mut map: Map<String, Value> = serde_json::from_str(&field.value).unwrap_or_default();
    map.remove(name);
    serde_json::to_string_pretty(&map).unwrap_or_default()
}

fn is_scalar(value: &Value) -> bool {
    value.is_string() || value.is_number()
}

fn is_die(value: &Value) -> bool {
    value["id"].is_string()
        && value["faces"].as_array().is_some_and(|faces| {
            faces.iter().all(|face| {
                face.is_null()
                    || face == BLANK
                    || face
                        .as_object()
                        .is_some_and(|face| face.values().all(Value::is_i64))
            })
        })
}

fn plain(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| value.to_string())
}

fn like(old: &Value, text: &str) -> Value {
    if !old.is_number() {
        return json!(text);
    }
    let text = text.trim();
    text.parse::<i64>()
        .map(Value::from)
        .or_else(|_| text.parse::<f64>().map(Value::from))
        .unwrap_or_else(|_| old.clone())
}

fn faces(faces: &Value) -> String {
    faces
        .as_array()
        .into_iter()
        .flatten()
        .map(|face| match face.as_object() {
            Some(points) if !points.is_empty() => cost_text(face),
            _ => BLANK.to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn read_faces(text: &str) -> Option<Value> {
    text.split(',')
        .map(|face| match face.trim() {
            BLANK | "" => Some(json!({})),
            face => read_cost(&face.replace(" + ", ", ")),
        })
        .collect::<Option<Vec<_>>>()
        .map(Value::Array)
}

/// `{"Brawn": 1, "Vision": 2}` reads as `Brawn 1 + Vision 2`.
pub fn cost_text(cost: &Value) -> String {
    cost.as_object()
        .into_iter()
        .flatten()
        .map(|(name, points)| format!("{name} {points}"))
        .collect::<Vec<_>>()
        .join(" + ")
}

/// `None` while the text is not a cost yet.
pub fn read_cost(text: &str) -> Option<Value> {
    let mut cost = Map::new();
    for part in text
        .split([',', '+'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        let (name, points) = part.rsplit_once(' ')?;
        cost.insert(name.trim().to_string(), json!(points.parse::<i64>().ok()?));
    }
    Some(Value::Object(cost))
}

impl Studio {
    /// A character with every field a premade of this ruleset has, or else of
    /// its family.
    pub(crate) fn ruleset_sheet(&self, ruleset: &str) -> Sheet {
        let premade = |book: &Book| {
            let sheet = &book.character_library["shipped"][0]["sheet"];
            sheet.is_object().then(|| crate::catalog::sheet_of(sheet))
        };
        let Some(own) = self.books.iter().find(|book| book.id == ruleset) else {
            return Sheet::default();
        };
        premade(own)
            .or_else(|| {
                self.books
                    .iter()
                    .filter(|book| book.family == own.family)
                    .find_map(premade)
            })
            .unwrap_or_default()
    }

    /// Fields the ruleset's premade has and the selected character does not.
    pub(crate) fn missing_sheet_fields(&self) -> Vec<SheetField> {
        let Some(scene) = self.open_scenario() else {
            return Vec::new();
        };
        let Some(sheet) = self.selected_sheet() else {
            return Vec::new();
        };
        self.ruleset_sheet(&scene.ruleset)
            .fields
            .into_iter()
            .filter(|field| sheet.fields.iter().all(|held| held.key != field.key))
            .collect()
    }

    pub(crate) fn selected_sheet(&self) -> Option<&Sheet> {
        let crate::model::Selection::Sheet(id) = &self.selection else {
            return None;
        };
        self.open_scenario()?
            .sheets
            .iter()
            .find(|sheet| sheet.id == *id)
    }

    fn change_sheet(&mut self, change: impl FnOnce(&mut Sheet)) {
        if self.refuse_locked_scenario() {
            return;
        }
        let crate::model::Selection::Sheet(id) = self.selection.clone() else {
            return;
        };
        if let Some(sheet) = self
            .open_scenario_mut()
            .and_then(|scene| scene.sheets.iter_mut().find(|sheet| sheet.id == id))
        {
            change(sheet);
        }
        self.dirty = true;
        self.load_fields();
    }

    pub(crate) fn add_missing_sheet_fields(&mut self) {
        let missing = self.missing_sheet_fields();
        self.change_sheet(|sheet| sheet.fields.extend(missing));
    }

    pub(crate) fn add_sheet_entry(&mut self, key: &str) {
        let text = self.draft_mut(&format!("sheet.{key}.+")).text.clone();
        let Some(field) = self
            .selected_sheet()
            .and_then(|sheet| sheet.fields.iter().find(|field| field.key == key))
        else {
            return;
        };
        match with_entry(field, &text) {
            Ok(value) => self.set_sheet_field(key, value),
            Err(message) => self.status = message,
        }
    }

    pub(crate) fn remove_sheet_entry(&mut self, key: &str, name: &str) {
        let Some(value) = self
            .selected_sheet()
            .and_then(|sheet| sheet.fields.iter().find(|field| field.key == key))
            .map(|field| without_entry(field, name))
        else {
            return;
        };
        self.set_sheet_field(key, value);
    }

    fn set_sheet_field(&mut self, key: &str, value: String) {
        self.change_sheet(|sheet| {
            if let Some(field) = sheet.fields.iter_mut().find(|field| field.key == key) {
                field.value = value;
            }
        });
    }
}

/// The small buttons beside a named field.
pub fn entry_button(
    k: &Kit,
    label: &'static str,
    key: String,
    press: impl Fn(&mut Studio) + 'static,
) -> rune::El {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(press)
        .build(k)
        .key(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(value: Value) -> SheetField {
        SheetField {
            key: "it".into(),
            value: value.to_string(),
            long: true,
            json: true,
        }
    }

    #[test]
    fn a_sheet_part_is_edited_as_words_and_keeps_its_kind() {
        let skills = field(json!({"Stealth": 40, "Spot Hidden": 25}));
        assert_eq!(
            drafts(&skills),
            [
                ("sheet.it.=Stealth".into(), "40".into()),
                ("sheet.it.=Spot Hidden".into(), "25".into()),
                ("sheet.it.+".into(), String::new()),
            ]
        );
        let read = |text: &str| serde_json::from_str::<Value>(text).unwrap();
        let typed = |text: &'static str| {
            move |key: &str| (key == "sheet.it.=Stealth").then(|| text.to_string())
        };
        assert_eq!(
            read(&written(&skills, typed("55"))),
            json!({"Stealth": 55, "Spot Hidden": 25})
        );
        assert_eq!(
            read(&written(&skills, typed("5x"))),
            json!({"Stealth": 40, "Spot Hidden": 25}),
            "a half-typed score keeps the last number"
        );
        assert_eq!(
            read(&with_entry(&skills, "Occult: 5").unwrap()),
            json!({"Stealth": 40, "Spot Hidden": 25, "Occult": 5})
        );
        assert!(with_entry(&skills, "Occult").is_err());
        assert!(with_entry(&skills, "Occult: some").is_err());
        assert!(with_entry(&skills, "Stealth: 5").is_err());

        let aspects = field(json!(["Lattice Scribe", "Overcommits"]));
        assert_eq!(
            parts(&aspects),
            Parts::Lines("Lattice Scribe\nOvercommits".into())
        );
        assert_eq!(
            read(&written(&aspects, |_| Some("One\n\n Two ".into()))),
            json!(["One", "Two"])
        );
    }

    #[test]
    fn dice_faces_are_written_as_words() {
        let dice = field(json!([
            {"id": "iron", "faces": [{"Brawn": 1}, "blank", {}, {"Brawn": 1, "Vision": 2}]},
        ]));
        let Parts::Dice(rows) = parts(&dice) else {
            panic!("dice open as dice");
        };
        assert_eq!(
            rows,
            [(
                "iron".to_string(),
                "Brawn 1, blank, blank, Brawn 1 + Vision 2".to_string()
            )]
        );
        let changed = written(&dice, |_| {
            Some("Finesse 2, blank, Brawn 1 + Vision 2".into())
        });
        assert_eq!(
            serde_json::from_str::<Value>(&changed).unwrap(),
            json!([{"id": "iron", "faces": [{"Finesse": 2}, {}, {"Brawn": 1, "Vision": 2}]}])
        );
        let half = written(&dice, |_| Some("Fine".into()));
        assert_eq!(
            serde_json::from_str::<Value>(&half).unwrap(),
            serde_json::from_str::<Value>(&dice.value).unwrap()
        );
    }
}
