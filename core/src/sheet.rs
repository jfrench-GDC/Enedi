//! Project numeric seeds for one actor. The caller supplies only uninitialised
//! resources and one character sheet, never another seat or the whole campaign.
use serde_json::{Map, Value};

use crate::model::SheetBinding;

pub(crate) const NOT_WRITABLE: &str =
    "this sheet number is worked out from others, so an action cannot change it";

fn lookup<'a>(table: Option<&'a Value>, field: &str) -> Result<Option<&'a Value>, String> {
    let Some(table) = table.and_then(Value::as_object) else {
        return Ok(None);
    };
    if let Some(value) = table.get(field) {
        return Ok(Some(value));
    }
    let wanted = field.trim().to_lowercase();
    let mut matches = table
        .iter()
        .filter(|(name, _)| name.trim().to_lowercase() == wanted);
    let found = matches.next().map(|(_, value)| value);
    if matches.next().is_some() {
        return Err(format!("Ambiguous sheet field {field}"));
    }
    Ok(found)
}

fn number(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.trim().parse().ok())
}

/// Every number the sheet gives, and why each of the others cannot be read.
///
/// One bad number stops only the actions that read it, so it is not an error here.
/// A binding the author has to repair still is.
pub fn read(resources: &Value, sheet: &Value) -> Result<Value, String> {
    let mut out = Map::new();
    let mut unread = Map::new();
    for (id, resource) in resources
        .as_object()
        .ok_or("Expected resource definitions")?
    {
        let Some(binding) = resource.get("sheet").filter(|v| !v.is_null()) else {
            continue;
        };
        let path = format!("resources/{id}/sheet");
        if resource
            .get("owner")
            .is_some_and(|owner| owner != "personal")
        {
            return Err(format!(
                "{path}: a sheet binding requires a personal resource"
            ));
        }
        let selector = crate::migration::sheet_binding(binding, &path)?;
        let field = &selector.field;
        let read = || -> Result<Option<i64>, String> {
            let field_at = |name: &str| lookup(sheet.get(name), field);
            let value = match selector.source.as_str() {
                // Stable custom keys are exact. Named adapters for older character
                // formats retain case-insensitive lookup within the selected table.
                "field" => sheet.get("fields").and_then(|fields| fields.get(field)),
                "track" => sheet.get("tracks").and_then(|tracks| tracks.get(field)),
                "skill" => field_at("skills")?,
                "action" => field_at("actions")?,
                "investigative" => field_at("investigative")?,
                "stat" => field_at("stats")?,
                "attribute" => field_at("ranks")?,
                "modifier" => match field_at("modifiers")? {
                    Some(v) if !v.is_null() => Some(v),
                    _ => field_at("proficiency")?,
                },
                "entry" => Some(crate::creation_plan::at(sheet, field)),
                "scalar" => None,
                _ => return Ok(None),
            };
            let projected = if selector.source == "scalar" {
                crate::catalogues::legacy_sheet_scalar(sheet, field)?
            } else {
                match value {
                    None | Some(Value::Null) => None,
                    Some(v) if v == "" => None,
                    Some(v) => Some(
                        number(v)
                            .ok_or_else(|| format!("The sheet needs a whole number for {field}"))?,
                    ),
                }
            };
            if projected.is_none()
                && resource.get("missing").and_then(Value::as_str) == Some("required")
            {
                return Err(format!(
                    "The sheet has no number for {field}. Fill the sheet to use this."
                ));
            }
            if let Some(n) = projected {
                let low = resource.get("min").and_then(Value::as_i64).unwrap_or(0);
                let high = resource
                    .get("max")
                    .and_then(Value::as_i64)
                    .unwrap_or(i64::MAX);
                if !(low..=high).contains(&n) {
                    return Err(format!(
                        "The sheet's {field} is {n}, outside bounds. This game needs {low} to {high}."
                    ));
                }
            }
            Ok(projected)
        };
        match read() {
            Ok(Some(n)) => {
                out.insert(id.clone(), Value::from(n));
            }
            Ok(None) => {}
            Err(reason) => {
                unread.insert(id.clone(), Value::from(reason));
            }
        }
    }
    Ok(serde_json::json!({"values": out, "unread": unread}))
}

/// The top field and the rest of a path that reaches inside the sheet.
fn nested<'a>(sheet: &Value, binding: &'a SheetBinding) -> Option<(&'a str, &'a str)> {
    let inside = binding.source == "entry" && sheet.get(&binding.field).is_none();
    binding.field.split_once('.').filter(|_| inside)
}

fn put(rows: &mut Value, path: &str, value: Value) {
    match path.split_once('.') {
        Some((head, rest)) if rows.get(path).is_none() => put(&mut rows[head], rest, value),
        _ => rows[path] = value,
    }
}

/// The sheet's table for a binding, or nothing when the number stands on its own.
fn table(source: &str) -> Option<&'static str> {
    Some(match source {
        "field" => "fields",
        "track" => "tracks",
        "skill" => "skills",
        "action" => "actions",
        "investigative" => "investigative",
        "stat" => "stats",
        "attribute" => "ranks",
        _ => return None,
    })
}

/// A modifier or a role bonus is worked out from other numbers on the sheet.
pub(crate) fn writable(binding: &SheetBinding) -> bool {
    table(&binding.source).is_some()
        || binding.source == "entry"
        || (binding.source == "scalar" && crate::catalogues::stored_sheet_scalar(&binding.field))
}

/// Whether a balance is the sheet's hit points.
pub(crate) fn is_health(resource: &Value) -> bool {
    resource["sheet"]["hp"] == true || resource["sheet"]["entry"] == "hp"
}

/// What finished balances change on one character's sheet, as whole top-level fields.
///
/// Only a resource whose `read` is `linked` is written. The sheet is its one home,
/// so `values` must come from an action that began with [`read`] of this sheet. A
/// number the sheet could not give was never played, so it is left alone.
pub fn write(resources: &Value, sheet: &Value, values: &Value) -> Result<Value, String> {
    let linked: Map<String, Value> = resources
        .as_object()
        .ok_or("Expected resource definitions")?
        .iter()
        .filter(|(_, resource)| resource["read"] == "linked")
        .map(|(id, resource)| (id.clone(), resource.clone()))
        .collect();
    let linked = Value::Object(linked);
    let found = read(&linked, sheet)?;
    let mut out = Map::new();
    for (id, resource) in linked.as_object().into_iter().flatten() {
        let Some(value) = values.get(id).and_then(Value::as_i64) else {
            continue;
        };
        let before = found["values"].get(id).or_else(|| resource.get("initial"));
        if found["unread"].get(id).is_some() || before.and_then(Value::as_i64) == Some(value) {
            continue;
        }
        let path = format!("resources/{id}/sheet");
        let binding = crate::migration::sheet_binding(&resource["sheet"], &path)?;
        if !writable(&binding) {
            return Err(format!("{path}: {NOT_WRITABLE}"));
        }
        if let Some((name, rest)) = nested(sheet, &binding) {
            let rows = out.entry(name).or_insert_with(|| sheet[name].clone());
            put(rows, rest, value.into());
            continue;
        }
        let Some(name) = table(&binding.source) else {
            out.insert(binding.field, value.into());
            continue;
        };
        let rows = out
            .entry(name)
            .or_insert_with(|| match sheet.get(name) {
                Some(rows @ Value::Object(_)) => rows.clone(),
                _ => Value::Object(Map::new()),
            })
            .as_object_mut()
            .ok_or("Expected a sheet table")?;
        // Custom fields and tracks are exact. Older tables match any case.
        let exact = matches!(name, "fields" | "tracks") || rows.contains_key(&binding.field);
        let wanted = binding.field.trim().to_lowercase();
        let key = rows
            .keys()
            .find(|key| !exact && key.trim().to_lowercase() == wanted)
            .cloned()
            .unwrap_or(binding.field);
        rows.insert(key, value.into());
    }
    Ok(Value::Object(out))
}

/// The same numbers for a caller that needs all of them. The first bad one is an error.
pub fn seed(resources: &Value, sheet: &Value) -> Result<Value, String> {
    let mut found = read(resources, sheet)?;
    match found["unread"]
        .as_object()
        .and_then(|rows| rows.iter().next())
    {
        Some((id, reason)) => Err(format!(
            "resources/{id}/sheet: {}",
            reason.as_str().unwrap_or_default()
        )),
        None => Ok(found["values"].take()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn a_linked_number_is_written_back_where_it_was_read() {
        let rules = json!({
            "hp":{"sheet":{"hp":true},"read":"linked","min":-10,"max":999,"initial":10},
            "surges":{"sheet":{"surges":true},"read":"linked","max":9,"initial":1},
            "tide":{"sheet":{"field":"Tide"},"read":"linked","max":9},
            "aim":{"sheet":{"skill":"Aim"},"read":"linked","max":9},
            "seeded":{"sheet":{"field":"Tide"},"max":9}
        });
        let data = json!({"hp":7,"fields":{"Tide":2,"other":5},"skills":{" aim":3}});
        let same = json!({"hp":7,"surges":1,"tide":2,"aim":3,"seeded":8});
        assert_eq!(write(&rules, &data, &same).unwrap(), json!({}));
        let after = json!({"hp":-3,"surges":0,"tide":4,"aim":1,"seeded":8});
        assert_eq!(
            write(&rules, &data, &after).unwrap(),
            json!({"hp":-3,"surges":0,"fields":{"Tide":4,"other":5},"skills":{" aim":1}})
        );
        // A number the sheet could not give was never played.
        let broken = json!({"hp":"many"});
        assert_eq!(write(&rules, &broken, &json!({"hp":4})).unwrap(), json!({}));
        let path = json!({"str":{"sheet":{"entry":"abilities.STR"},"read":"linked","max":9},
            "ac":{"sheet":{"entry":"ac"},"read":"linked","max":30}});
        let hero = json!({"ac": 12, "abilities": {"STR": 2, "DEX": 1}});
        assert_eq!(seed(&path, &hero).unwrap(), json!({"str": 2, "ac": 12}));
        assert_eq!(
            write(&path, &hero, &json!({"str": 1, "ac": 13})).unwrap(),
            json!({"ac": 13, "abilities": {"STR": 1, "DEX": 1}})
        );
        assert_eq!(seed(&path, &json!({"ac": 12})).unwrap(), json!({"ac": 12}));

        let derived = json!({"m":{"sheet":{"modifier":"STR"},"read":"linked","max":9}});
        assert!(write(&derived, &json!({}), &json!({"m":4})).is_err());
    }
    #[test]
    fn missing_zero_invalid_and_cross_scope_are_distinct() {
        let mut rules = json!({
            "a":{"sheet":{"field":"Tide"},"max":10},
            "b":{"sheet":{"modifier":"Tide"}},
            "c":{"sheet":{"skill":"Tide"}},
            "Tide":{"initial":5}
        });
        let data = json!({"fields":{"tide":8},"modifiers":{"Tide":0},"proficiency":{"Tide":4},"skills":{"tide":"3"}});
        assert_eq!(seed(&rules, &data).unwrap(), json!({"b":0,"c":3}));
        for bad in [json!(true), json!(1.5), json!(11)] {
            assert!(seed(&rules, &json!({"fields":{"Tide":bad}})).is_err());
        }
        rules["a"]["owner"] = json!("shared");
        assert!(seed(&rules, &data).unwrap_err().contains("personal"));
        rules["a"]["owner"] = json!("personal");
        rules["a"]["missing"] = json!("required");
        assert!(seed(&rules, &json!({"fields":{}}))
            .unwrap_err()
            .contains("no number"));
        rules["a"]["missing"] = json!("optional");
        assert_eq!(seed(&rules, &json!({"fields":{}})).unwrap(), json!({}));
        rules["a"]["missing"] = json!("required");
        let found = read(&rules, &json!({"skills":{"Tide":3}})).unwrap();
        assert_eq!(found["values"], json!({"c":3}));
        assert!(found["unread"]["a"]
            .as_str()
            .unwrap()
            .contains("no number for Tide"));
    }
}
