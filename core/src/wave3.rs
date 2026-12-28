//! Authored wave 3 overlays. Costs, dice, thresholds, and consequences live in
//! the JSON documents. This module loads a named overlay. It does not decide a
//! family from a label, and it does not evaluate a check.

use serde_json::Value;

const OVERLAYS: &[&str] = &[
    include_str!("../wave3/d20.json"),
    include_str!("../wave3/fifth.json"),
    include_str!("../wave3/fourth.json"),
    include_str!("../wave3/osr.json"),
    include_str!("../wave3/tiny.json"),
    include_str!("../wave3/icrpg.json"),
    include_str!("../wave3/gurps.json"),
    include_str!("../wave3/ore.json"),
];

fn loaded() -> Result<Vec<Value>, String> {
    OVERLAYS
        .iter()
        .map(|raw| serde_json::from_str(raw).map_err(|err| format!("wave 3 overlay: {err}")))
        .collect()
}

/// Return the authored overlay whose revision is `m2-{name}-wave3`.
pub fn document(name: &str) -> Result<Value, String> {
    let revision = format!("m2-{name}-wave3");
    for doc in loaded()? {
        if doc.get("revision").and_then(Value::as_str) == Some(revision.as_str()) {
            return Ok(doc);
        }
    }
    Err(format!("unknown wave 3 overlay {name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by_revision(revision: &str) -> Value {
        loaded()
            .unwrap()
            .into_iter()
            .find(|doc| doc.get("revision").and_then(Value::as_str) == Some(revision))
            .unwrap_or_else(|| panic!("missing overlay {revision}"))
    }

    #[test]
    fn each_wave3_overlay_loads_as_authored_procedures() {
        let docs = loaded().unwrap();
        assert_eq!(docs.len(), 8);
        for doc in docs {
            let procedures = doc
                .get("procedures")
                .and_then(Value::as_array)
                .unwrap_or_else(|| panic!("overlay has no procedures"));
            assert!(!procedures.is_empty(), "overlay is empty");
            let revision = doc.get("revision").and_then(Value::as_str).unwrap();
            let name = revision
                .strip_prefix("m2-")
                .and_then(|rest| rest.strip_suffix("-wave3"))
                .unwrap();
            assert_eq!(document(name).unwrap()["revision"], doc["revision"]);
        }
        assert!(document("ember").is_err());
    }

    #[test]
    fn seated_initiative_reads_the_authored_dexterity_resource() {
        let doc = by_revision("m2-d20-wave3");
        let initiative = doc["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "initiative")
            .unwrap();
        let text = initiative.to_string();
        assert!(text.contains("resource.dex"));
        assert!(!text.contains("resource.modifier"));
    }

    #[test]
    fn seated_concentration_reads_the_authored_constitution_resource() {
        let doc = by_revision("m2-fifth-wave3");
        let concentration = doc["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "concentration")
            .unwrap();
        let text = concentration.to_string();
        assert!(text.contains("resource.constitution"));
        assert!(!text.contains("resource.modifier"));
    }
}
