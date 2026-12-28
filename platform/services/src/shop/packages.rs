//! Shop adapters for marketplace package decisions. The decisions live in
//! `enedi_core::packages`. This module only maps JSON in and out.

use enedi_core::packages::{
    decide_campaign_pin, decide_campaign_rollback, decide_campaign_upgrade, decide_install,
    decide_library_rollback, decide_publication, parse_manifest, Available, CampaignPin,
    InstalledPackage,
};
use serde_json::{json, Value};

fn installed_from(value: &Value) -> Result<InstalledPackage, String> {
    serde_json::from_value(value.clone()).map_err(|_| "The install record is incomplete.".into())
}

fn available_from(value: &Value) -> Vec<Available> {
    value
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    Some(Available {
                        kind: row.get("kind")?.as_str()?.to_string(),
                        item_id: row.get("item_id")?.as_str()?.to_string(),
                        version: row.get("version").and_then(Value::as_i64).unwrap_or(0),
                        catalog: row.get("catalog").and_then(Value::as_bool).unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn pin_from(value: &Value) -> Result<CampaignPin, String> {
    serde_json::from_value(value.clone()).map_err(|_| "The campaign pin is incomplete.".into())
}

pub fn decide_install_json(input: &Value) -> Result<Value, String> {
    let manifest = parse_manifest(input.get("manifest").unwrap_or(&Value::Null))?;
    let sha256 = input
        .get("sha256")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let current = match input.get("current") {
        None | Some(Value::Null) => None,
        Some(value) => Some(installed_from(value)?),
    };
    let available = available_from(input.get("available").unwrap_or(&Value::Null));
    let plan = decide_install(&manifest, &sha256, current.as_ref(), &available)?;
    Ok(json!({
        "kind": plan.kind,
        "item_id": plan.item_id,
        "version": plan.version,
        "sha256": plan.sha256,
        "keep_previous": plan.keep_previous,
    }))
}

pub fn decide_library_rollback_json(input: &Value) -> Result<Value, String> {
    let current = match input.get("current") {
        None | Some(Value::Null) => None,
        Some(value) => Some(installed_from(value)?),
    };
    let previous = match input.get("previous") {
        None | Some(Value::Null) => None,
        Some(value) => Some(installed_from(value)?),
    };
    let restored = decide_library_rollback(current.as_ref(), previous.as_ref())?;
    serde_json::to_value(restored).map_err(|err| err.to_string())
}

pub fn decide_publication_json(input: &Value) -> Result<Value, String> {
    let versions: Vec<i64> = input
        .get("approved_versions")
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default();
    Ok(json!({ "version": decide_publication(&versions)? }))
}

pub fn decide_campaign_pin_json(input: &Value) -> Result<Value, String> {
    let campaign_id = input
        .get("campaign_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let scenario = installed_from(input.get("scenario").unwrap_or(&Value::Null))?;
    let ruleset = installed_from(input.get("ruleset").unwrap_or(&Value::Null))?;
    let pin = decide_campaign_pin(campaign_id, &scenario, &ruleset)?;
    serde_json::to_value(pin).map_err(|err| err.to_string())
}

pub fn decide_campaign_upgrade_json(input: &Value) -> Result<Value, String> {
    let current = pin_from(input.get("current").unwrap_or(&Value::Null))?;
    let scenario = installed_from(input.get("scenario").unwrap_or(&Value::Null))?;
    let ruleset = installed_from(input.get("ruleset").unwrap_or(&Value::Null))?;
    let available = available_from(input.get("available").unwrap_or(&Value::Null));
    let manifest = parse_manifest(input.get("manifest").unwrap_or(&Value::Null))?;
    let intentional = input
        .get("intentional")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let pin = decide_campaign_upgrade(
        &current,
        &scenario,
        &ruleset,
        &available,
        &manifest,
        intentional,
    )?;
    serde_json::to_value(pin).map_err(|err| err.to_string())
}

pub fn decide_campaign_rollback_json(input: &Value) -> Result<Value, String> {
    let current = pin_from(input.get("current").unwrap_or(&Value::Null))?;
    let previous = match input.get("previous") {
        None | Some(Value::Null) => None,
        Some(value) => Some(pin_from(value)?),
    };
    let pin = decide_campaign_rollback(&current, previous.as_ref())?;
    serde_json::to_value(pin).map_err(|err| err.to_string())
}
