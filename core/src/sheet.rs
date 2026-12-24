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
    let report = project(resources, sheet, &Value::Null)?;
    if let Some(id) = report["missing"].as_array().and_then(|rows| rows.first()) {
        return Err(format!(
            "resources/{id}/sheet: supply the required sheet value"
        ));
    }
    Ok(report["values"].clone())
}

/// Project live inputs every turn. Existing seeded balances always win, including zero.
pub fn project(resources: &Value, sheet: &Value, saved: &Value) -> Result<Value, String> {
    let mut missing = Vec::new();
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
        if !selector.is_live() && saved.get(id).is_some() {
            continue;
        }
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
        } else if selector.is_required() {
            missing.push(id);
        } else if selector.is_live() {
            out.insert(
                id.clone(),
                resource.get("initial").cloned().unwrap_or(Value::from(0)),
            );
        }
    }
    Ok(serde_json::json!({"values":out,"missing":missing}))
}

/// Follow declared reads, costs, writes and helper calls, excluding literal data.
pub(crate) fn uses(doc: &Value, row: &Value, resource: &str, other: bool) -> bool {
    let reference = format!("{}resource.{resource}", if other { "aim." } else { "" });
    let mut seen = std::collections::BTreeSet::new();
    let mut todo = vec![row];
    while let Some(node) = todo.pop() {
        match node {
            Value::Object(map) if !map.contains_key("lit") => {
                if node["ref"] == reference
                    || (node["resource"] == resource && (node["target"] == "other") == other)
                {
                    return true;
                }
                if node["op"] == "call" {
                    if let Some(id) = node["procedure"].as_str().filter(|id| seen.insert(*id)) {
                        if let Some(helper) = doc["procedures"]
                            .as_array()
                            .and_then(|rows| rows.iter().find(|p| p["id"] == id))
                        {
                            todo.push(helper);
                        }
                    }
                }
                todo.extend(map.values());
            }
            Value::Array(items) => todo.extend(items),
            _ => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn live_fallback_refreshes_without_refilling_the_seed() {
        let rules = json!({
            "once":{"initial":5,"sheet":{"field":"tide"}},
            "current":{"initial":3,"sheet":{"field":"tide","live":true}},
            "required":{"sheet":{"track":"tide","live":true,"required":true}}
        });
        let saved = json!({"once":0,"current":6,"required":1});
        let absent = project(&rules, &json!({}), &saved).unwrap();
        assert_eq!(
            absent,
            json!({"values":{"current":3},"missing":["required"]})
        );
        let found = project(
            &rules,
            &json!({"fields":{"tide":0},"tracks":{"tide":4}}),
            &saved,
        )
        .unwrap();
        assert_eq!(
            found,
            json!({"values":{"current":0,"required":4},"missing":[]})
        );
    }

    #[test]
    fn helper_reads_respect_literals_and_the_target_seat() {
        let doc = json!({"procedures":[
            {"id":"root","steps":[{"op":"call","procedure":"transfer"}]},
            {"id":"transfer","steps":[
                {"op":"adjust","target":"other","resource":"pool","amount":{"ref":"resource.units"}},
                {"op":"set","value":{"lit":{"ref":"resource.decoy"}}}
            ]}
        ]});
        let action = &doc["procedures"][0];
        assert!(uses(&doc, action, "pool", true));
        assert!(!uses(&doc, action, "pool", false));
        assert!(uses(&doc, action, "units", false));
        assert!(!uses(&doc, action, "decoy", false));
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
    }
}
