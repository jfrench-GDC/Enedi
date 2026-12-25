//! Project numeric seeds for one actor. The caller supplies only uninitialised
//! resources and one character sheet, never another seat or the whole campaign.
use serde_json::{Map, Value};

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

/// A missing field leaves the authored initial value intact. Zero is present.
pub fn seed(resources: &Value, sheet: &Value) -> Result<Value, String> {
    let mut out = Map::new();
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
            "scalar" => None,
            _ => return Err(format!("{path}: unsupported source")),
        };
        let projected = if selector.source == "scalar" {
            crate::catalogues::legacy_sheet_scalar(sheet, field)?
        } else {
            match value {
                None | Some(Value::Null) => None,
                Some(v) if v == "" => None,
                Some(v) => {
                    Some(number(v).ok_or_else(|| format!("{path}: expected a whole number"))?)
                }
            }
        };
        if projected.is_none()
            && resource.get("missing").and_then(Value::as_str) == Some("required")
        {
            return Err(format!(
                "{path}: the sheet has no number for {field}. Fill the sheet or keep the starting value."
            ));
        }
        if let Some(n) = projected {
            let low = resource.get("min").and_then(Value::as_i64).unwrap_or(0);
            let high = resource
                .get("max")
                .and_then(Value::as_i64)
                .unwrap_or(i64::MAX);
            if !(low..=high).contains(&n) {
                return Err(format!("{path}: sheet value outside bounds"));
            }
            out.insert(id.clone(), Value::from(n));
        }
    }
    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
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
    }
}
