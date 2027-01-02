//! In-process authoring compiler. Rehearsal walks an authoring case and the
//! executor walks a campaign procedure. A check's margin is [`resolution`].
#[cfg(not(target_arch = "wasm32"))]
pub mod asset_file;
pub mod assist;
pub mod boards;
pub mod body;
pub mod bonds;
#[cfg(not(target_arch = "wasm32"))]
mod book_history;
pub mod book_plan;
#[cfg(not(target_arch = "wasm32"))]
mod book_playtest;
#[cfg(not(target_arch = "wasm32"))]
pub mod campaign_backup;
pub mod card_columns;
pub mod card_drafts;
pub mod card_layouts;
pub mod card_lists;
pub mod card_moves;
pub mod card_offers;
pub mod card_parts;
pub mod card_play;
pub mod card_proofs;
pub mod card_pulls;
pub mod card_slots;
pub mod card_ties;
pub mod careers;
#[cfg(not(target_arch = "wasm32"))]
pub mod catalogue_play;
mod catalogues;
pub mod character_brief;
pub mod checks;
pub mod clocks;
pub mod commitments;
mod compiler;
#[cfg(not(target_arch = "wasm32"))]
mod connections;
pub mod content;
pub mod contests;
pub mod crafts;
mod creation_party;
pub mod creation_plan;
#[cfg(not(target_arch = "wasm32"))]
pub mod desk_voice;
pub mod diagnostic;
pub mod disclosure;
pub mod document;
pub mod evidence_walk;
pub mod executor;
pub mod frame;
#[cfg(not(target_arch = "wasm32"))]
pub mod game_files;
#[cfg(not(target_arch = "wasm32"))]
pub mod gm_context;
#[cfg(not(target_arch = "wasm32"))]
pub mod gm_desk;
mod gm_hand;
#[cfg(not(target_arch = "wasm32"))]
mod gm_words;
mod graph_view;
pub mod history;
#[cfg(not(target_arch = "wasm32"))]
pub mod host_http;
#[cfg(not(target_arch = "wasm32"))]
pub mod host_store;
pub mod input_sources;
pub mod journeys;
pub mod kernel;
pub mod kernel_document;
pub mod knowledge;
pub mod library;
pub mod local_model;
pub mod measure;
pub mod media;
pub mod migration;
pub mod model;
pub mod modifiers;
#[cfg(not(target_arch = "wasm32"))]
pub mod native_desk;
#[cfg(not(target_arch = "wasm32"))]
pub mod native_host;
pub mod offers;
pub mod own_creation;
pub mod pack;
pub mod pack_harvest;
#[cfg(not(target_arch = "wasm32"))]
pub mod pack_launch;
pub mod packages;
pub mod past_commands;
pub mod payments;
pub mod piles;
mod place_sounds;
pub mod platform;
pub mod powers;
pub mod procedure_diagnose;
pub mod protocol;
pub mod provider;
pub mod questions;
pub mod rehearsal;
pub(crate) mod remembered;
pub mod replay;
pub mod resolution;
pub mod responses;
pub mod rule_cases;
pub mod rule_index;
pub mod rule_words;
#[cfg(not(target_arch = "wasm32"))]
pub mod rules_file;
pub mod scenario_check;
pub mod scenario_edit;
pub mod scenario_file;
pub mod scenario_play;
#[cfg(not(target_arch = "wasm32"))]
pub mod scenario_seed;
pub mod scene_graph;
pub mod scenes;
pub mod scoring;
pub mod seat_view;
pub mod seats;
pub mod selection;
pub mod session_host;
pub mod setup;
pub mod sheet;
pub mod source;
pub mod spinners;
mod staged;
#[cfg(not(target_arch = "wasm32"))]
pub mod stats;
#[cfg(not(target_arch = "wasm32"))]
pub mod store;
pub mod story_beat;
mod symbol_dice;
#[cfg(not(target_arch = "wasm32"))]
pub mod table_ai;
#[cfg(not(target_arch = "wasm32"))]
pub mod table_cli;
mod table_facts;
#[cfg(not(target_arch = "wasm32"))]
pub mod table_host;
pub mod teams;
pub mod telling;
pub mod try_it;
pub mod turns;
#[cfg(not(target_arch = "wasm32"))]
pub mod typed_line;
pub mod voice;
pub mod wav;
pub mod wave3;
pub mod whole;
pub mod yaml_out;
pub use compiler::{compile, Report};
use model::Ruleset;
pub use model::AUTHORING_FORMAT;
use serde_json::{json, Value};

/// Every field is classified by its owning subdocument. Only rules and the
/// format version enter the digest. No string-pattern checks on field names.
pub fn schema() -> Value {
    fn mark(x: &mut Value, role: &str) {
        if let Some(props) = x.get_mut("properties").and_then(Value::as_object_mut) {
            for v in props.values_mut() {
                v["x-enedi-role"] = json!(role);
            }
        }
        match x {
            Value::Object(m) => {
                for c in m.values_mut() {
                    mark(c, role)
                }
            }
            Value::Array(a) => {
                for c in a {
                    mark(c, role)
                }
            }
            _ => {}
        }
    }
    let mut s = serde_json::to_value(schemars::schema_for!(Ruleset)).unwrap();
    mark(&mut s, "executable");
    s["properties"]["presentation"]["x-enedi-role"] = json!("presentation");
    for key in ["Presentation", "Panel"] {
        mark(&mut s["$defs"][key], "presentation")
    }
    s
}

/// Missing or non-`authoring_v2` format is a compile diagnostic. Other parse
/// failures stay serde errors. The diagnostic object is a [`diagnostic::Diagnostic`].
fn unknown_format(value: &Value) -> Option<Report> {
    if value.get("format").and_then(Value::as_str) == Some(AUTHORING_FORMAT) {
        return None;
    }
    let message = match value.get("format") {
        None => format!("missing format; expected {AUTHORING_FORMAT}"),
        Some(found) => format!("unknown format {found}; expected {AUTHORING_FORMAT}"),
    };
    let mut report = Report::default();
    report.diagnostics.push(diagnostic::Diagnostic::error(
        "/format",
        "UNKNOWN_FORMAT",
        message,
    ));
    Some(report)
}

pub fn compile_json(source: &str) -> Result<String, serde_json::Error> {
    let _timed = crate::measure::span(crate::measure::Work::Compile);
    let value: Value = serde_json::from_str(source)?;
    if let Some(report) = unknown_format(&value) {
        return serde_json::to_string(&report);
    }
    let doc: Ruleset = serde_json::from_value(value)?;
    serde_json::to_string(&compile(&doc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn minimal(format: Option<&str>) -> String {
        let mut doc = json!({
            "rules": {
                "owners": [], "fields": [], "facts": [], "tracks": [], "resources": [],
                "dice": [], "zones": [], "decks": [], "object_types": [], "templates": [],
                "places": [], "connections": [], "climates": [], "conditions": [],
                "clocks": [], "tables": [], "values": [], "procedures": [], "actions": [],
                "seats": [], "book_entries": [], "book_links": []
            },
            "presentation": {"title": "", "labels": {}, "advice": [], "panels": []}
        });
        if let Some(format) = format {
            doc["format"] = json!(format);
        }
        doc.to_string()
    }

    fn compiled(source: &str) -> Value {
        serde_json::from_str(&compile_json(source).unwrap()).unwrap()
    }

    #[test]
    fn format_constant_is_the_only_schema_value() {
        assert_eq!(
            serde_json::to_value(model::Version::AuthoringV2).unwrap(),
            json!(AUTHORING_FORMAT)
        );
        assert_eq!(
            schema()["$defs"]["Version"]["enum"],
            json!([AUTHORING_FORMAT])
        );
    }

    #[test]
    fn unknown_or_missing_format_is_a_diagnostic() {
        let ok = compiled(&minimal(Some(AUTHORING_FORMAT)));
        assert_eq!(ok["diagnostics"], json!([]));
        assert_eq!(ok["plan"]["format"], json!(AUTHORING_FORMAT));

        let missing = compiled(&minimal(None));
        let unknown = compiled(&minimal(Some("authoring_v1")));
        for report in [&missing, &unknown] {
            assert_eq!(report["plan"], Value::Null);
            assert_eq!(report["diagnostics"].as_array().unwrap().len(), 1);
            assert_eq!(report["diagnostics"][0]["path"], "/format");
            assert_eq!(report["diagnostics"][0]["code"], "UNKNOWN_FORMAT");
        }
        assert_eq!(
            missing["diagnostics"][0]["message"],
            "missing format; expected authoring_v2"
        );
        assert_eq!(
            unknown["diagnostics"][0]["message"],
            "unknown format \"authoring_v1\"; expected authoring_v2"
        );
    }
}
