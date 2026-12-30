//! Shared arithmetic for dice whose faces contain named pips.
use crate::model::FaceValue;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(crate) type Pips = BTreeMap<String, i64>;

/// Keep the serialized identity of existing blank and single-symbol faces.
pub(crate) fn face_value(pips: &Pips) -> FaceValue {
    match (pips.len(), pips.first_key_value()) {
        (0, _) => FaceValue::Blank,
        (1, Some((name, 1))) => FaceValue::Symbol(name.clone()),
        _ => FaceValue::Pips(pips.clone()),
    }
}

pub(crate) fn typed_pips(face: &FaceValue) -> Pips {
    match face {
        FaceValue::Symbol(name) => BTreeMap::from([(name.clone(), 1)]),
        FaceValue::Pips(pips) => pips.clone(),
        FaceValue::Blank | FaceValue::Number(_) => BTreeMap::new(),
    }
}

/// Read a face from the version-1 procedure snapshot. Keep the compatibility
/// coercions here; the typed importer accepts only positive integer pips.
pub(crate) fn saved_pips(face: &Value) -> Pips {
    face.as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| {
            let count = match value {
                Value::Bool(flag) => Some(i64::from(*flag)),
                Value::Number(number) => number
                    .as_i64()
                    .or_else(|| number.as_f64().map(|n| n as i64)),
                _ => None,
            }?;
            Some((name.clone(), count))
        })
        .collect()
}

pub(crate) fn checked_total(face: &Pips) -> Result<i64, String> {
    face.values()
        .try_fold(0i64, |sum, &count| sum.checked_add(count))
        .ok_or_else(|| "Face point overflow".into())
}

/// Return the increased face and whether it now shows a new symbol.
pub(crate) fn raise(mut face: Pips, attribute: &str, cap: i64) -> Result<(Pips, bool), String> {
    let total = checked_total(&face)?
        .checked_add(1)
        .ok_or("Face point overflow")?;
    if total > cap {
        return Err(format!("a face may hold at most {cap} points"));
    }
    let shown = face.entry(attribute.to_owned()).or_default();
    let new_symbol = *shown <= 0;
    *shown = shown.checked_add(1).ok_or("Face point overflow")?;
    Ok((face, new_symbol))
}

pub(crate) fn gather(pool: &mut Pips, face: Pips) -> Result<(), String> {
    for (attribute, count) in face {
        if count != 0 {
            let total = pool.entry(attribute).or_default();
            *total = total.checked_add(count).ok_or("Pool point overflow")?;
        }
    }
    Ok(())
}

/// The legacy procedure format names one uniform draw request for the pool.
/// Check the same bounds in the offer, rehearsal, and live command.
pub(crate) fn pool_draw(widths: impl IntoIterator<Item = usize>) -> Result<(i64, i64), String> {
    let mut widths = widths.into_iter();
    let width = widths.next().ok_or("no such die")?;
    let mut count = 1;
    if width < 2 {
        return Err("dice must share a face count".into());
    }
    for other in widths {
        if width != other {
            return Err("dice must share a face count".into());
        }
        count += 1;
    }
    if width > 1000 || count > 100 {
        return Err("Invalid action dice".into());
    }
    Ok((count, width as i64))
}

/// The list on each character's sheet that holds their own dice, and the most
/// points a face of them may show.
pub(crate) fn kept_on_sheet(document: &Value) -> Option<(&str, i64)> {
    let mut rows = document["dice"].as_array().into_iter().flatten();
    let row = rows.find(|row| row["sheet"].is_string())?;
    Some((row["sheet"].as_str()?, row["cap"].as_i64().unwrap_or(1)))
}

/// One character's own dice as a table plays them.
pub(crate) fn from_sheet(document: &Value, sheet: &Value) -> Option<Value> {
    let (list, cap) = kept_on_sheet(document)?;
    let dice = sheet[list].as_array()?.iter().enumerate().map(|(n, die)| {
        let faces = die["faces"].as_array().into_iter().flatten();
        let faces: Vec<Pips> = faces.map(saved_pips).collect();
        let id = die["id"].as_str().filter(|id| !id.is_empty());
        let id = id.map_or_else(|| format!("die-{}", n + 1), str::to_string);
        json!({"id": id, "cap": cap, "faces": faces})
    });
    Some(dice.collect())
}

/// Four dice for a page that tries a book out with nobody's sheet at hand. They
/// show each symbol the book's own dice give something for, and a blank.
pub(crate) fn sample(document: &Value) -> Option<Value> {
    fn symbols(node: &Value, found: &mut std::collections::BTreeSet<String>) {
        if node["op"] == "pool" {
            found.extend(
                node["gives"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(name, _)| name.clone()),
            );
        }
        match node {
            Value::Array(rows) => rows.iter().for_each(|row| symbols(row, found)),
            Value::Object(row) => row.values().for_each(|row| symbols(row, found)),
            _ => {}
        }
    }
    let (list, _) = kept_on_sheet(document)?;
    let mut found = std::collections::BTreeSet::new();
    symbols(&document["procedures"], &mut found);
    let mut faces: Vec<Value> = found.iter().map(|name| json!({name: 1})).collect();
    faces.resize(faces.len().max(3), json!({}));
    faces.push(json!({}));
    let dice: Vec<Value> = (0..4).map(|_| json!({"faces": faces})).collect();
    from_sheet(document, &json!({list: dice}))
}

/// Put dice changed in play back on the sheet they came from.
pub(crate) fn onto_sheet(document: &Value, dice: &Value, sheet: &mut Value) {
    let Some((list, _)) = kept_on_sheet(document) else {
        return;
    };
    let Some(dice) = dice.as_array() else {
        return;
    };
    let before = sheet[list].as_array().cloned().unwrap_or_default();
    let rows = dice.iter().enumerate().map(|(n, die)| {
        let mut row = before.get(n).cloned().unwrap_or_else(|| json!({}));
        row["id"] = die["id"].clone();
        row["faces"] = die["faces"].clone();
        row
    });
    sheet[list] = rows.collect();
}

/// Where a face is, as one answer: the die's place and the face's place.
fn spot(answer: &str) -> Option<(usize, usize)> {
    let (die, face) = answer.split_once(':')?;
    Some((die.parse().ok()?, face.parse().ok()?))
}

fn face_words(face: &Pips) -> String {
    if face.is_empty() {
        return "blank".into();
    }
    let shown = face.iter().map(|(name, count)| match count {
        1 => name.clone(),
        _ => format!("{count} {name}"),
    });
    shown.collect::<Vec<_>>().join(", ")
}

/// An answer for each face of these dice that shows one of `shows`, or that has
/// room for another point when nothing is named.
pub(crate) fn faces_to_pick(dice: Option<&Value>, shows: &Value) -> Vec<Value> {
    let wanted: Vec<&str> = (shows.as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .collect();
    let mut out = Vec::new();
    for (d, die) in dice
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        for (f, face) in die["faces"].as_array().into_iter().flatten().enumerate() {
            let face = saved_pips(face);
            let open = if wanted.is_empty() {
                face.values().sum::<i64>() < die["cap"].as_i64().unwrap_or(1)
            } else {
                face.keys().any(|name| wanted.contains(&name.as_str()))
            };
            if open {
                let name = die["id"].as_str().unwrap_or_default().replace('-', " ");
                let label = format!("{name}, face {}: {}", f + 1, face_words(&face));
                out.push(json!({"id": format!("{d}:{f}"), "label": capital(&label)}));
            }
        }
    }
    out
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Blank a picked face, or add a point to it. Says whether the face now shows
/// something it did not.
pub(crate) fn change_picked(
    dice: &mut Value,
    answer: &str,
    attribute: Option<&str>,
) -> Result<bool, String> {
    let (die, index) = spot(answer).ok_or("no such face")?;
    let cap = dice[die]["cap"].as_i64().unwrap_or(1);
    let face = dice
        .get_mut(die)
        .and_then(|die| die["faces"].get_mut(index))
        .ok_or("no such face")?;
    let (pips, new_symbol) = match attribute {
        Some(name) => raise(saved_pips(face), name, cap)?,
        None => (Pips::new(), false),
    };
    *face = json!(pips);
    Ok(new_symbol)
}

pub(crate) fn saved_die_width(die: &Value) -> usize {
    die.get("faces")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

/// Resolve the same live die/face and check its cap for offers and execution.
pub(crate) struct FaceChange {
    pub die: usize,
    pub index: usize,
    pub pips: Pips,
    pub new_symbol: bool,
}

pub(crate) fn saved_raise(
    dice: Option<&Value>,
    id: &str,
    index: Option<usize>,
    attribute: &str,
) -> Result<FaceChange, String> {
    let (die_index, die) = dice
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .find(|(_, die)| die.get("id").and_then(Value::as_str) == Some(id))
        .ok_or_else(|| format!("no such die {id}"))?;
    let index = index.ok_or("no such face")?;
    let face = die
        .get("faces")
        .and_then(Value::as_array)
        .and_then(|faces| faces.get(index))
        .ok_or("no such face")?;
    let cap = die.get("cap").and_then(Value::as_i64).unwrap_or(1);
    let (pips, new_symbol) = raise(saved_pips(face), attribute, cap)?;
    Ok(FaceChange {
        die: die_index,
        index,
        pips,
        new_symbol,
    })
}
