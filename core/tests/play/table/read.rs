//! Short ways to read and change the JSON that a table answers with.

use serde::Serialize;
use serde_json::{json, Map, Value};

pub trait Read {
    fn n(&self) -> i64;
    fn s(&self) -> &str;
    fn rows(&self) -> &[Value];
    fn rows_mut(&mut self) -> &mut Vec<Value>;
    fn pairs(&self) -> &Map<String, Value>;
    fn len(&self) -> usize;
    fn truthy(&self) -> bool;
    fn at(&self, key: &str) -> &Value;
    fn on(&self, key: &str) -> bool;
    fn off(&self, key: &str) -> bool;
    fn has(&self, what: impl Serialize) -> bool;
    fn get_or(&self, key: &str, other: impl Serialize) -> Value;
    fn or(&self, other: impl Serialize) -> Value;
    fn push(&mut self, row: impl Serialize);
    fn insert(&mut self, at: usize, row: impl Serialize);
    fn extend(&mut self, rows: impl Serialize);
    fn update(&mut self, fields: impl Serialize);
    fn drop_key(&mut self, key: &str) -> Value;
    /// The dropped field, or this when there was none.
    fn drop_or(&mut self, key: &str, other: impl Serialize) -> Value;
}

impl Read for Value {
    fn n(&self) -> i64 {
        self.as_i64()
            .unwrap_or_else(|| panic!("{self} is not a whole number"))
    }

    fn s(&self) -> &str {
        self.as_str()
            .unwrap_or_else(|| panic!("{self} is not a text"))
    }

    fn rows(&self) -> &[Value] {
        self.as_array()
            .unwrap_or_else(|| panic!("{self} is not a list"))
    }

    fn rows_mut(&mut self) -> &mut Vec<Value> {
        self.as_array_mut().expect("a list")
    }

    fn pairs(&self) -> &Map<String, Value> {
        self.as_object()
            .unwrap_or_else(|| panic!("{self} has no named fields"))
    }

    /// How many rows, fields or letters there are.
    fn len(&self) -> usize {
        match self {
            Value::Array(rows) => rows.len(),
            Value::Object(fields) => fields.len(),
            Value::String(text) => text.chars().count(),
            other => panic!("{other} has no length"),
        }
    }

    /// Whether it says anything: not null, false, zero or empty.
    fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Bool(yes) => *yes,
            Value::Number(number) => number.as_f64() != Some(0.0),
            _ => self.len() > 0,
        }
    }

    /// A field that has to be there.
    fn at(&self, key: &str) -> &Value {
        self.get(key)
            .unwrap_or_else(|| panic!("there is no {key} in {self}"))
    }

    /// Whether a field that has to be there says anything.
    fn on(&self, key: &str) -> bool {
        self.at(key).truthy()
    }

    /// Whether a field that has to be there says nothing.
    fn off(&self, key: &str) -> bool {
        !self.on(key)
    }

    /// Whether a list holds this row, an object this field, or a text these letters.
    fn has(&self, what: impl Serialize) -> bool {
        let what = json!(what);
        match self {
            Value::Array(rows) => rows.contains(&what),
            Value::Object(fields) => fields.contains_key(what.s()),
            Value::String(text) => text.contains(what.s()),
            other => panic!("{other} holds nothing"),
        }
    }

    fn get_or(&self, key: &str, other: impl Serialize) -> Value {
        self.get(key).cloned().unwrap_or_else(|| json!(other))
    }

    /// This, or something else when it says nothing.
    fn or(&self, other: impl Serialize) -> Value {
        if self.truthy() {
            self.clone()
        } else {
            json!(other)
        }
    }

    fn push(&mut self, row: impl Serialize) {
        let row = json!(row);
        self.as_array_mut().expect("a list").push(row);
    }

    fn insert(&mut self, at: usize, row: impl Serialize) {
        let row = json!(row);
        self.as_array_mut().expect("a list").insert(at, row);
    }

    fn extend(&mut self, rows: impl Serialize) {
        let rows = json!(rows);
        let held = self.as_array_mut().expect("a list");
        held.extend(rows.rows().iter().cloned());
    }

    /// Lay these fields over the ones that are there.
    fn update(&mut self, fields: impl Serialize) {
        let fields = json!(fields);
        let held = self.as_object_mut().expect("named fields");
        for (key, value) in fields.pairs() {
            held.insert(key.clone(), value.clone());
        }
    }

    fn drop_key(&mut self, key: &str) -> Value {
        let held = self.as_object_mut().expect("named fields");
        held.shift_remove(key).unwrap_or_default()
    }

    fn drop_or(&mut self, key: &str, other: impl Serialize) -> Value {
        let held = self.as_object_mut().expect("named fields");
        held.shift_remove(key).unwrap_or_else(|| json!(other))
    }
}

/// The fields of the first with those of the second laid over them.
pub fn merged(first: impl Serialize, over: impl Serialize) -> Value {
    let mut all = json!(first);
    all.update(over);
    all
}

/// The rows of each list, one list after the other.
pub fn joined(first: impl Serialize, then: impl Serialize) -> Value {
    let mut all = json!(first);
    all.extend(then);
    all
}

/// The row with this id. The test fails when there is none.
pub fn by_id<'a>(rows: &'a Value, id: &str) -> &'a Value {
    maybe_by_id(rows, id).unwrap_or_else(|| panic!("no row {id} in {rows}"))
}

pub fn by_id_mut<'a>(rows: &'a mut Value, id: &str) -> &'a mut Value {
    let found = rows.rows_mut().iter_mut().find(|row| row["id"] == id);
    found.unwrap_or_else(|| panic!("no row {id}"))
}

pub fn maybe_by_id<'a>(rows: &'a Value, id: &str) -> Option<&'a Value> {
    rows.rows().iter().find(|row| row["id"] == id)
}

pub fn list<T: Serialize>(rows: impl IntoIterator<Item = T>) -> Value {
    rows.into_iter().map(|row| json!(row)).collect()
}

/// A list without repeats, in an order that does not depend on how it was made.
pub fn set<T: Serialize>(rows: impl IntoIterator<Item = T>) -> Value {
    let mut rows: Vec<Value> = rows.into_iter().map(|row| json!(row)).collect();
    rows.sort_by_key(Value::to_string);
    rows.dedup();
    Value::Array(rows)
}

pub fn object<T: Serialize>(rows: impl IntoIterator<Item = (String, T)>) -> Value {
    rows.into_iter()
        .map(|(key, row)| (key, json!(row)))
        .collect()
}

/// The names of the fields that an object holds.
pub fn keys(value: &Value) -> Value {
    list(value.pairs().keys())
}

/// The words of a text, or the JSON of anything else.
pub fn text(value: impl Serialize) -> String {
    match json!(value) {
        Value::String(text) => text,
        other => other.to_string(),
    }
}

/// Each word with a capital, as a label is written.
pub fn title(name: &str) -> String {
    let words = name.split_inclusive(|letter: char| !letter.is_alphanumeric());
    words.map(capital).collect()
}

/// The first letter as a capital.
pub fn capital(name: &str) -> String {
    let mut letters = name.chars();
    let first = letters
        .next()
        .map(|letter| letter.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}
