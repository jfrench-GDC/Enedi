//! Shared arithmetic for dice whose faces contain named pips.
use crate::model::FaceValue;
use serde_json::Value;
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
