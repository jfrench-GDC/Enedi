//! Reads the games and tables that were recorded while the Python rules still ran.

use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use lzma_rust2::XzReader;
use serde_json::{json, Map, Value};

/// The recordings in one folder, in order.
pub fn files(folder: &str) -> Vec<PathBuf> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(folder);
    let rows = std::fs::read_dir(folder).unwrap();
    let mut files: Vec<_> = rows.map(|entry| entry.unwrap().path()).collect();
    files.sort();
    files
}

pub fn read(file: &Path) -> HashMap<String, Value> {
    let packed = BufReader::new(File::open(file).unwrap());
    let kept = BufReader::new(XzReader::new(packed, false));
    serde_json::from_reader(kept).unwrap()
}

/// `old` with the recorded change made to it.
pub fn change(old: &Value, told: &Value) -> Value {
    if told.is_null() {
        return old.clone();
    }
    if let Some(new) = told.get("is") {
        return new.clone();
    }
    if let Some(rows) = told.get("keys").and_then(Value::as_object) {
        let mut new = old.as_object().unwrap().clone();
        for key in told["gone"].as_array().into_iter().flatten() {
            new.shift_remove(key.as_str().unwrap());
        }
        for (key, row) in rows {
            let made = change(new.get(key).unwrap_or(&Value::Null), row);
            new.insert(key.clone(), made);
        }
        if let Some(order) = told["order"].as_array() {
            let mut sorted = Map::new();
            for key in order {
                let key = key.as_str().unwrap();
                sorted.insert(key.into(), new.shift_remove(key).unwrap());
            }
            new = sorted;
        }
        return Value::Object(new);
    }
    let place = |key: &str| told[key].as_u64().unwrap() as usize;
    if let Some(old) = old.as_str() {
        let old: Vec<char> = old.chars().collect();
        let (start, end) = (place("at"), place("at") + place("cut"));
        let put = told["put"].as_str().unwrap();
        let new: String = old[..start]
            .iter()
            .copied()
            .chain(put.chars())
            .chain(old[end..].iter().copied())
            .collect();
        return json!(new);
    }
    let old = old.as_array().unwrap();
    if told.get("rows").is_some() {
        // A row past the end is told from the last one.
        let row = |at: usize| change(&old[at.min(old.len() - 1)], &told["rows"][at.to_string()]);
        return (0..place("long")).map(row).collect();
    }
    let mut new = old.clone();
    let at = place("at");
    new.splice(
        at..at + place("cut"),
        told["put"].as_array().unwrap().iter().cloned(),
    );
    Value::Array(new)
}
