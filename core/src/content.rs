//! YAML and JSON import/export for a saved authoring document.
//!
//! `authoring_v2` is the only format this importer accepts. Credits, stable
//! references, and asset file names the creator already wrote travel with the
//! document. They are not played seats, and this importer does not fetch,
//! copy, or invent them. An unknown format, a reference the document does not
//! already name, or an asset path that leaves the file is refused. Nothing is
//! imported in that case. PDF extraction and pack conversion stay outside this
//! reader: they would write a scenario the file did not already contain.

use crate::compiler::Diagnostic;
use crate::model::{Presentation, Rules, Version, AUTHORING_FORMAT};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
struct Credit {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    designer: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    publisher: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    developer: String,
}

impl Credit {
    fn is_empty(&self) -> bool {
        self.designer.is_empty()
            && self.author.is_empty()
            && self.publisher.is_empty()
            && self.developer.is_empty()
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ReferenceKind {
    Procedure,
    Book,
    Seat,
    Asset,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum AssetKind {
    Image,
    Audio,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Reference {
    id: String,
    kind: ReferenceKind,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Asset {
    id: String,
    kind: AssetKind,
    #[serde(rename = "ref")]
    file: String,
    #[serde(default, skip_serializing_if = "Credit::is_empty")]
    credit: Credit,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct SavedContent {
    format: Version,
    rules: Rules,
    presentation: Presentation,
    #[serde(default, skip_serializing_if = "Credit::is_empty")]
    credit: Credit,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    references: Vec<Reference>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    assets: Vec<Asset>,
}

const CREDIT_FIELDS: &[&str] = &["designer", "author", "publisher", "developer"];
const ASSET_FIELDS: &[&str] = &["id", "kind", "ref", "credit"];
const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];
const AUDIO_EXT: &[&str] = &["ogg", "mp3", "wav", "m4a", "aac", "flac", "webm"];

/// Read a YAML or JSON saved document. Unknown formats come back as diagnostics.
pub fn import_saved(text: &str) -> String {
    match load(text) {
        Ok(document) => serde_json::to_string(&json!({
            "ok": true,
            "document": document,
        }))
        .expect("import report"),
        Err(diagnostics) => refused(diagnostics),
    }
}

/// Write a document previously returned by [`import_saved`]. `encoding` is `json` or `yaml`.
pub fn export_saved(document: &str, encoding: &str) -> String {
    if encoding != "json" && encoding != "yaml" {
        return refused(vec![diagnostic(
            "/encoding",
            "UNSUPPORTED_ENCODING",
            format!("unsupported encoding \"{encoding}\". Use json or yaml. Nothing was exported."),
        )]);
    }
    let value: Value = match serde_json::from_str(document) {
        Ok(value) => value,
        Err(err) => {
            return refused(vec![diagnostic(
                "/",
                "INVALID_DOCUMENT",
                format!("could not read the document as JSON: {err} Nothing was exported."),
            )])
        }
    };
    let text = serde_json::to_string(&value).expect("document json");
    let saved = match load(&text) {
        Ok(saved) => saved,
        Err(diagnostics) => return refused(diagnostics),
    };
    let body = match encoding {
        "json" => serde_json::to_string(&saved).map_err(|err| err.to_string()),
        // JSON values keep externally tagged enums as mappings. Writing the
        // struct directly would emit YAML tags such as `!literal`, which this
        // importer does not read back.
        "yaml" => serde_json::to_value(&saved)
            .map_err(|err| err.to_string())
            .and_then(|value| serde_yaml::to_string(&value).map_err(|err| err.to_string())),
        _ => unreachable!("encoding is checked above"),
    };
    match body {
        Ok(body) => serde_json::to_string(&json!({
            "ok": true,
            "encoding": encoding,
            "body": body,
        }))
        .expect("export report"),
        Err(err) => refused(vec![diagnostic(
            "/",
            "EXPORT_FAILED",
            format!("could not write {encoding}: {err} Nothing was exported."),
        )]),
    }
}

fn load(text: &str) -> Result<SavedContent, Vec<Diagnostic>> {
    let value = prepare(parse_text(text)?)?;
    let document: SavedContent =
        serde_json::from_value(value).map_err(|err| vec![invalid_document(&err)])?;
    let problems = unknown_references(&document);
    if !problems.is_empty() {
        return Err(problems);
    }
    Ok(document)
}

fn prepare(mut value: Value) -> Result<Value, Vec<Diagnostic>> {
    if !value.is_object() {
        return Err(vec![diagnostic(
            "/",
            "INVALID_DOCUMENT",
            "saved content must be a mapping. This file was not imported.",
        )]);
    }
    if let Some(problem) = unknown_format(&value) {
        return Err(vec![problem]);
    }
    let credit = value.get("credit").cloned();
    if let Some(problem) = credit_fields(credit.as_ref()) {
        return Err(vec![problem]);
    }
    let references = value.get("references").cloned();
    if let Some(problem) = reference_shape(references.as_ref()) {
        return Err(vec![problem]);
    }
    trim_asset_refs(&mut value);
    let assets = value.get("assets").cloned();
    if let Some(problem) = asset_fields(assets.as_ref()) {
        return Err(vec![problem]);
    }
    if let Some(map) = value.as_object_mut() {
        strip_null(map, "credit");
        strip_null(map, "references");
        strip_null(map, "assets");
        if let Some(rows) = map.get_mut("assets").and_then(Value::as_array_mut) {
            for row in rows {
                if let Some(object) = row.as_object_mut() {
                    strip_null(object, "credit");
                }
            }
        }
    }
    Ok(value)
}

fn trim_asset_refs(value: &mut Value) {
    let Some(rows) = value.get_mut("assets").and_then(Value::as_array_mut) else {
        return;
    };
    for row in rows {
        let Some(object) = row.as_object_mut() else {
            continue;
        };
        if let Some(Value::String(file)) = object.get_mut("ref") {
            *file = file.trim().to_string();
        }
    }
}

fn strip_null(map: &mut Map<String, Value>, key: &str) {
    if map.get(key).is_some_and(Value::is_null) {
        map.remove(key);
    }
}

fn parse_text(text: &str) -> Result<Value, Vec<Diagnostic>> {
    let trimmed = text.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() {
        return Err(vec![diagnostic(
            "/",
            "EMPTY_DOCUMENT",
            "This file is empty. This file was not imported.",
        )]);
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return serde_json::from_str(trimmed).map_err(|err| {
            vec![diagnostic(
                "/",
                "UNREADABLE",
                format!("could not read this file as JSON: {err} This file was not imported."),
            )]
        });
    }
    let yaml: serde_yaml::Value = serde_yaml::from_str(trimmed).map_err(|err| {
        vec![diagnostic(
            "/",
            "UNREADABLE",
            format!("could not read this file as YAML: {err} This file was not imported."),
        )]
    })?;
    let mut value = serde_json::to_value(yaml).map_err(|err| {
        vec![diagnostic(
            "/",
            "UNREADABLE",
            format!("could not read this YAML as a document: {err} This file was not imported."),
        )]
    })?;
    // The saved rules use integers. YAML may surface a whole number as a float.
    whole_numbers(&mut value);
    Ok(value)
}

fn whole_numbers(value: &mut Value) {
    match value {
        Value::Array(items) => {
            for item in items {
                whole_numbers(item);
            }
        }
        Value::Object(map) => {
            for item in map.values_mut() {
                whole_numbers(item);
            }
        }
        Value::Number(number) if number.as_i64().is_none() => {
            if let Some(float) = number.as_f64() {
                if float.fract() == 0.0 && (i64::MIN as f64..=i64::MAX as f64).contains(&float) {
                    *value = json!(float as i64);
                }
            }
        }
        _ => {}
    }
}

fn unknown_format(value: &Value) -> Option<Diagnostic> {
    match value.get("format") {
        Some(Value::String(found)) if found == AUTHORING_FORMAT => None,
        None => Some(diagnostic(
            "/format",
            "UNKNOWN_FORMAT",
            format!(
                "missing format; expected {AUTHORING_FORMAT}. Add format: {AUTHORING_FORMAT}. This file was not imported."
            ),
        )),
        Some(found) => Some(diagnostic(
            "/format",
            "UNKNOWN_FORMAT",
            format!(
                "unknown format {found}; expected {AUTHORING_FORMAT}. Change format to {AUTHORING_FORMAT}. This file was not imported."
            ),
        )),
    }
}

fn credit_fields(credit: Option<&Value>) -> Option<Diagnostic> {
    credit_at("/credit", credit)
}

fn credit_at(path: &str, credit: Option<&Value>) -> Option<Diagnostic> {
    let credit = credit?;
    if credit.is_null() {
        return None;
    }
    let Some(map) = credit.as_object() else {
        return Some(diagnostic(
            path,
            "INVALID_CREDIT",
            "credit must name designer, author, publisher, and developer. This file was not imported.",
        ));
    };
    for key in map.keys() {
        if !CREDIT_FIELDS.contains(&key.as_str()) {
            return Some(diagnostic(
                &format!("{path}/{key}"),
                "UNSUPPORTED_FIELD",
                format!(
                    "unsupported credit field \"{key}\". Use designer, author, publisher, or developer. This file was not imported."
                ),
            ));
        }
    }
    None
}

fn reference_shape(references: Option<&Value>) -> Option<Diagnostic> {
    let references = references?;
    if references.is_null() {
        return None;
    }
    let Some(rows) = references.as_array() else {
        return Some(diagnostic(
            "/references",
            "INVALID_REFERENCE",
            "references must be a list of id and kind. This file was not imported.",
        ));
    };
    for (index, row) in rows.iter().enumerate() {
        let path = format!("/references/{index}");
        let Some(object) = row.as_object() else {
            return Some(diagnostic(
                &path,
                "INVALID_REFERENCE",
                "each reference needs an id and a kind. This file was not imported.",
            ));
        };
        match object.get("kind").and_then(Value::as_str) {
            Some("procedure" | "book" | "seat" | "asset") => {}
            Some(kind) => {
                return Some(diagnostic(
                    &format!("{path}/kind"),
                    "UNSUPPORTED_REFERENCE",
                    format!(
                        "unsupported reference kind \"{kind}\". Use procedure, book, seat, or asset. This file was not imported."
                    ),
                ))
            }
            None => {
                return Some(diagnostic(
                    &format!("{path}/kind"),
                    "INVALID_REFERENCE",
                    "each reference needs kind procedure, book, seat, or asset. This file was not imported.",
                ))
            }
        }
        if object.get("id").and_then(Value::as_str).is_none() {
            return Some(diagnostic(
                &format!("{path}/id"),
                "INVALID_REFERENCE",
                "each reference needs an id. This file was not imported.",
            ));
        }
    }
    None
}

fn unknown_references(document: &SavedContent) -> Vec<Diagnostic> {
    let procedures: BTreeSet<_> = document
        .rules
        .procedures
        .iter()
        .map(|procedure| format!("{}.procedure.{}", procedure.owner, procedure.id))
        .collect();
    let books: BTreeSet<_> = document
        .rules
        .book_links
        .iter()
        .map(|link| format!("{}/{}", link.chapter, link.entry))
        .collect();
    let seats: BTreeSet<_> = document
        .rules
        .seats
        .iter()
        .map(|seat| format!("{}.seat.{}", seat.owner, seat.id))
        .collect();
    let assets: BTreeSet<_> = document
        .assets
        .iter()
        .map(|asset| asset.id.clone())
        .collect();
    let mut problems = Vec::new();
    for (index, reference) in document.references.iter().enumerate() {
        let known = match reference.kind {
            ReferenceKind::Procedure => procedures.contains(&reference.id),
            ReferenceKind::Book => books.contains(&reference.id),
            ReferenceKind::Seat => seats.contains(&reference.id),
            ReferenceKind::Asset => assets.contains(&reference.id),
        };
        if reference.id.is_empty() || !known {
            let expected = match reference.kind {
                ReferenceKind::Procedure => "procedure",
                ReferenceKind::Book => "book entry written as chapter/entry",
                ReferenceKind::Seat => "seat",
                ReferenceKind::Asset => "named asset",
            };
            problems.push(diagnostic(
                &format!("/references/{index}/id"),
                "UNKNOWN_REFERENCE",
                format!(
                    "reference \"{}\" does not match a {expected} in this file. Point it at one this document already names. This file was not imported.",
                    reference.id
                ),
            ));
        }
    }
    problems
}

fn asset_fields(assets: Option<&Value>) -> Option<Diagnostic> {
    let assets = assets?;
    if assets.is_null() {
        return None;
    }
    let Some(rows) = assets.as_array() else {
        return Some(diagnostic(
            "/assets",
            "INVALID_ASSET",
            "assets must be a list of id, kind, and ref. This file was not imported.",
        ));
    };
    let mut seen = BTreeSet::new();
    for (index, row) in rows.iter().enumerate() {
        let path = format!("/assets/{index}");
        let Some(object) = row.as_object() else {
            return Some(diagnostic(
                &path,
                "INVALID_ASSET",
                "each asset needs an id, a kind, and a ref. This file was not imported.",
            ));
        };
        for key in object.keys() {
            if !ASSET_FIELDS.contains(&key.as_str()) {
                return Some(diagnostic(
                    &format!("{path}/{key}"),
                    "UNSUPPORTED_FIELD",
                    format!(
                        "unsupported asset field \"{key}\". Use id, kind, ref, or credit. This file was not imported."
                    ),
                ));
            }
        }
        let id = object.get("id").and_then(Value::as_str).unwrap_or("");
        if id.is_empty() {
            return Some(diagnostic(
                &format!("{path}/id"),
                "INVALID_ASSET",
                "each asset needs an id. This file was not imported.",
            ));
        }
        if !seen.insert(id.to_string()) {
            return Some(diagnostic(
                &format!("{path}/id"),
                "DUPLICATE_ASSET",
                format!(
                    "duplicate asset id \"{id}\". Keep the id this document already uses. This file was not imported."
                ),
            ));
        }
        let kind = match object.get("kind").and_then(Value::as_str) {
            Some(kind @ ("image" | "audio")) => kind,
            Some(kind) => {
                return Some(diagnostic(
                    &format!("{path}/kind"),
                    "UNSUPPORTED_ASSET",
                    format!(
                        "unsupported asset kind \"{kind}\". Use image or audio. This file was not imported."
                    ),
                ));
            }
            None => {
                return Some(diagnostic(
                    &format!("{path}/kind"),
                    "INVALID_ASSET",
                    "each asset needs kind image or audio. This file was not imported.",
                ));
            }
        };
        let Some(file) = object.get("ref").and_then(Value::as_str) else {
            return Some(diagnostic(
                &format!("{path}/ref"),
                "INVALID_ASSET",
                "each asset needs a ref. This file was not imported.",
            ));
        };
        if let Some(problem) = asset_ref(kind, file, &format!("{path}/ref")) {
            return Some(problem);
        }
        if let Some(problem) = credit_at(&format!("{path}/credit"), object.get("credit")) {
            return Some(problem);
        }
    }
    None
}

fn asset_ref(kind: &str, file: &str, path: &str) -> Option<Diagnostic> {
    if file.is_empty() {
        return Some(diagnostic(
            path,
            "INVALID_ASSET",
            "each asset needs a ref. This file was not imported.",
        ));
    }
    if file.len() > 240 {
        return Some(diagnostic(
            path,
            "INVALID_ASSET",
            format!(
                "asset ref \"{file}\" is longer than 240 characters. Shorten the file name. This file was not imported."
            ),
        ));
    }
    let lower = file.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("data:") {
        return Some(diagnostic(
            path,
            "UNSAFE_ASSET",
            format!(
                "asset ref \"{file}\" is a web address. Name a file in this document. This file was not imported."
            ),
        ));
    }
    if file.contains('\\') || file.contains('/') || file.contains(':') || file.contains('\0') {
        return Some(diagnostic(
            path,
            "UNSAFE_ASSET",
            format!(
                "asset ref \"{file}\" leaves this document. Use a file name or owner|file, not a path. This file was not imported."
            ),
        ));
    }
    let (owner, name) = if let Some((owner, name)) = file.split_once('|') {
        if owner.is_empty() || name.is_empty() || name.contains('|') {
            return Some(diagnostic(
                path,
                "INVALID_ASSET",
                format!(
                    "asset ref \"{file}\" must be a file name or owner|file. This file was not imported."
                ),
            ));
        }
        (Some(owner), name)
    } else {
        (None, file)
    };
    if owner.is_some_and(|part| !file_part_ok(part)) || !file_part_ok(name) {
        return Some(diagnostic(
            path,
            "UNSAFE_ASSET",
            format!(
                "asset ref \"{file}\" must name a file, not a hidden or parent path. This file was not imported."
            ),
        ));
    }
    if !extension_ok(kind, name) {
        let allowed = if kind == "image" {
            "png, jpg, jpeg, webp, or gif"
        } else {
            "ogg, mp3, wav, m4a, aac, flac, or webm"
        };
        return Some(diagnostic(
            path,
            "UNSUPPORTED_ASSET",
            format!(
                "asset ref \"{file}\" is not a {kind} file. Use {allowed}. This file was not imported."
            ),
        ));
    }
    None
}

fn file_part_ok(part: &str) -> bool {
    !part.is_empty()
        && part != "."
        && part != ".."
        && !part.starts_with('.')
        && !part.chars().any(char::is_control)
}

fn extension_ok(kind: &str, name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    if stem.is_empty() || ext.is_empty() {
        return false;
    }
    let ext = ext.to_ascii_lowercase();
    let allowed = if kind == "image" {
        IMAGE_EXT
    } else {
        AUDIO_EXT
    };
    allowed.contains(&ext.as_str())
}

fn invalid_document(err: &serde_json::Error) -> Diagnostic {
    let text = err.to_string();
    if let Some(name) = unknown_field_name(&text) {
        return diagnostic(
            &format!("/{name}"),
            "UNSUPPORTED_FIELD",
            format!(
                "unsupported field \"{name}\". Remove it. This file was not imported. ({text})"
            ),
        );
    }
    diagnostic(
        "/",
        "INVALID_DOCUMENT",
        format!("{text} This file was not imported."),
    )
}

fn unknown_field_name(text: &str) -> Option<&str> {
    let marker = "unknown field `";
    let start = text.find(marker)? + marker.len();
    let rest = text.get(start..)?;
    let end = rest.find('`')?;
    rest.get(..end)
}

fn diagnostic(path: &str, code: &'static str, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        path: path.to_string(),
        code,
        message: message.into(),
    }
}

fn refused(diagnostics: Vec<Diagnostic>) -> String {
    serde_json::to_string(&json!({
        "ok": false,
        "diagnostics": diagnostics,
    }))
    .expect("refusal report")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_rules() -> Value {
        json!({
            "owners": [],
            "fields": [],
            "facts": [],
            "tracks": [],
            "resources": [],
            "dice": [],
            "zones": [],
            "decks": [],
            "object_types": [],
            "templates": [],
            "places": [],
            "connections": [],
            "climates": [],
            "conditions": [],
            "clocks": [],
            "tables": [],
            "values": [],
            "procedures": [],
            "actions": [],
            "seats": [],
            "book_entries": [],
            "book_links": []
        })
    }

    fn bell() -> Value {
        let mut rules = empty_rules();
        rules["owners"] = json!([{"id": "ada", "scope": "character"}]);
        rules["resources"] = json!([{
            "id": "hope",
            "owner": "ada",
            "min": 0,
            "max": 3,
            "initial": 1
        }]);
        rules["procedures"] = json!([{
            "id": "search",
            "owner": "ada",
            "access": "player",
            "steps": [{"op": "remember", "amount": {"literal": 1}, "output": "spare"}]
        }]);
        rules["seats"] = json!([{
            "id": "player",
            "owner": "ada",
            "role": "player"
        }]);
        rules["book_entries"] = json!([{"chapter": "play", "id": "search"}]);
        rules["book_links"] = json!([{
            "procedure": "ada.procedure.search",
            "chapter": "play",
            "entry": "search"
        }]);
        json!({
            "format": AUTHORING_FORMAT,
            "credit": {
                "designer": "Mira Holt",
                "author": "Mira Holt",
                "developer": "Enedi"
            },
            "references": [
                {"id": "ada.procedure.search", "kind": "procedure"},
                {"id": "play/search", "kind": "book"},
                {"id": "ada.seat.player", "kind": "seat"}
            ],
            "rules": rules,
            "presentation": {
                "title": "Bell",
                "labels": {},
                "advice": [],
                "panels": []
            }
        })
    }

    fn parsed(report: &str) -> Value {
        serde_json::from_str(report).expect("report json")
    }

    #[test]
    fn unknown_or_missing_saved_format_is_refused() {
        let unknown = parsed(&import_saved("format: pack_v0\nid: bell\n"));
        let missing = parsed(&import_saved("id: bell\ntitle: Bell\n"));
        for report in [&unknown, &missing] {
            assert_eq!(report["ok"], false);
            assert!(report.get("document").is_none());
            assert_eq!(report["diagnostics"][0]["path"], "/format");
            assert_eq!(report["diagnostics"][0]["code"], "UNKNOWN_FORMAT");
            let message = report["diagnostics"][0]["message"].as_str().unwrap();
            assert!(message.contains(AUTHORING_FORMAT), "{message}");
            assert!(message.contains("not imported"), "{message}");
        }
        let message = unknown["diagnostics"][0]["message"].as_str().unwrap();
        assert!(message.contains("pack_v0"), "{message}");
        assert!(message.contains("Change format"), "{message}");
        let missing_message = missing["diagnostics"][0]["message"].as_str().unwrap();
        assert!(
            missing_message.contains("missing format"),
            "{missing_message}"
        );
        assert!(missing_message.contains("Add format"), "{missing_message}");
    }

    #[test]
    fn authoring_v2_round_trips_credits_references_and_seats() {
        let source = bell();
        let yaml = serde_yaml::to_string(&source).unwrap();
        let imported = parsed(&import_saved(&yaml));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = imported["document"].clone();
        assert_eq!(document["format"], AUTHORING_FORMAT);
        assert_eq!(document["credit"]["designer"], "Mira Holt");
        assert_eq!(document["credit"]["author"], "Mira Holt");
        assert_eq!(document["credit"]["developer"], "Enedi");
        assert!(document["credit"].get("publisher").is_none());
        assert_eq!(document["references"][0]["id"], "ada.procedure.search");
        assert_eq!(document["references"][1]["id"], "play/search");
        assert_eq!(document["references"][2]["id"], "ada.seat.player");
        assert_eq!(document["rules"]["resources"][0]["initial"], 1);
        assert_eq!(document["rules"]["seats"][0]["id"], "player");
        assert_eq!(document["rules"]["seats"][0]["role"], "player");
        assert_eq!(
            document["rules"]["book_links"][0]["procedure"],
            "ada.procedure.search"
        );

        let as_json = parsed(&export_saved(&document.to_string(), "json"));
        let as_yaml = parsed(&export_saved(&document.to_string(), "yaml"));
        assert_eq!(as_json["ok"], true, "{as_json}");
        assert_eq!(as_yaml["ok"], true, "{as_yaml}");
        let again_json = parsed(&import_saved(as_json["body"].as_str().unwrap()));
        let again_yaml = parsed(&import_saved(as_yaml["body"].as_str().unwrap()));
        assert_eq!(again_json["document"], document, "{again_json}");
        assert_eq!(
            again_yaml["document"], document,
            "{again_yaml}\n{}",
            as_yaml["body"]
        );

        let mut ruleset = document.clone();
        ruleset.as_object_mut().unwrap().remove("credit");
        ruleset.as_object_mut().unwrap().remove("references");
        let compiled: Value =
            serde_json::from_str(&crate::compile_json(&ruleset.to_string()).unwrap()).unwrap();
        assert_eq!(compiled["diagnostics"], json!([]));
        assert_eq!(
            compiled["plan"]["rules"]["seats"],
            document["rules"]["seats"]
        );
        assert_eq!(compiled["plan"]["rules"]["procedures"][0]["id"], "search");
    }

    #[test]
    fn unsupported_field_and_unknown_reference_are_refused() {
        let mut extra = bell();
        extra["layout"] = json!("table");
        let refused = parsed(&import_saved(&extra.to_string()));
        assert_eq!(refused["ok"], false);
        assert!(refused.get("document").is_none());
        assert_eq!(refused["diagnostics"][0]["code"], "UNSUPPORTED_FIELD");
        assert_eq!(refused["diagnostics"][0]["path"], "/layout");

        let mut missing_ref = bell();
        missing_ref["references"][0]["id"] = json!("ada.procedure.missing");
        let refused = parsed(&import_saved(&missing_ref.to_string()));
        assert_eq!(refused["ok"], false);
        assert_eq!(refused["diagnostics"][0]["code"], "UNKNOWN_REFERENCE");
        assert_eq!(refused["diagnostics"][0]["path"], "/references/0/id");
        let message = refused["diagnostics"][0]["message"].as_str().unwrap();
        assert!(message.contains("ada.procedure.missing"), "{message}");
        assert!(message.contains("not imported"), "{message}");
    }

    fn with_cover(mut source: Value) -> Value {
        source["assets"] = json!([{
            "id": "cover",
            "kind": "image",
            "ref": "bell.yaml|Cover.png",
            "credit": {"designer": "Mira Holt", "author": "Mira Holt"}
        }, {
            "id": "door",
            "kind": "audio",
            "ref": "door.ogg"
        }]);
        source["references"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "cover", "kind": "asset"}));
        source
    }

    #[test]
    fn asset_refs_round_trip_with_credits_and_the_named_seats() {
        let source = with_cover(bell());
        let imported = parsed(&import_saved(&serde_yaml::to_string(&source).unwrap()));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = imported["document"].clone();
        assert_eq!(document["assets"][0]["id"], "cover");
        assert_eq!(document["assets"][0]["kind"], "image");
        assert_eq!(document["assets"][0]["ref"], "bell.yaml|Cover.png");
        assert_eq!(document["assets"][0]["credit"]["designer"], "Mira Holt");
        assert_eq!(document["assets"][0]["credit"]["author"], "Mira Holt");
        assert!(document["assets"][0]["credit"].get("publisher").is_none());
        assert_eq!(document["assets"][1]["ref"], "door.ogg");
        assert!(document["assets"][1].get("credit").is_none());
        assert_eq!(document["references"][3]["id"], "cover");
        assert_eq!(document["references"][3]["kind"], "asset");
        assert_eq!(
            document["rules"]["seats"],
            json!([{"id": "player", "owner": "ada", "role": "player"}])
        );
        assert_eq!(document["credit"]["designer"], "Mira Holt");

        let as_json = parsed(&export_saved(&document.to_string(), "json"));
        let as_yaml = parsed(&export_saved(&document.to_string(), "yaml"));
        assert_eq!(
            parsed(&import_saved(as_json["body"].as_str().unwrap()))["document"],
            document
        );
        assert_eq!(
            parsed(&import_saved(as_yaml["body"].as_str().unwrap()))["document"],
            document
        );

        let mut ruleset = document.clone();
        let rules = ruleset.as_object_mut().unwrap();
        rules.remove("credit");
        rules.remove("references");
        rules.remove("assets");
        let compiled: Value =
            serde_json::from_str(&crate::compile_json(&ruleset.to_string()).unwrap()).unwrap();
        assert_eq!(compiled["diagnostics"], json!([]));
        assert_eq!(
            compiled["plan"]["rules"]["seats"],
            document["rules"]["seats"]
        );
        assert!(compiled["plan"].get("assets").is_none());
        assert!(compiled["plan"]["rules"].get("assets").is_none());

        let mut with_assets = ruleset;
        with_assets["assets"] = document["assets"].clone();
        let refused = crate::compile_json(&with_assets.to_string());
        assert!(
            refused.is_err(),
            "asset file names must stay off the compiled ruleset"
        );
    }

    #[test]
    fn unsafe_or_unknown_asset_ref_is_refused() {
        let refuse = |mut source: Value, edit: &dyn Fn(&mut Value)| {
            edit(&mut source);
            let report = parsed(&import_saved(&source.to_string()));
            assert_eq!(report["ok"], false, "{report}");
            assert!(report.get("document").is_none(), "{report}");
            report
        };
        let base = with_cover(bell());

        let path = refuse(base.clone(), &|source| {
            source["assets"][0]["ref"] = json!("../Cover.png");
        });
        assert_eq!(path["diagnostics"][0]["code"], "UNSAFE_ASSET");
        assert_eq!(path["diagnostics"][0]["path"], "/assets/0/ref");
        assert!(path["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("not imported"));

        let web = refuse(base.clone(), &|source| {
            source["assets"][0]["ref"] = json!("https://example.com/Cover.png");
        });
        assert_eq!(web["diagnostics"][0]["code"], "UNSAFE_ASSET");
        assert!(web["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("web address"));

        let kind = refuse(base.clone(), &|source| {
            source["assets"][0]["kind"] = json!("pdf");
        });
        assert_eq!(kind["diagnostics"][0]["code"], "UNSUPPORTED_ASSET");
        assert_eq!(kind["diagnostics"][0]["path"], "/assets/0/kind");

        let audio = refuse(base.clone(), &|source| {
            source["assets"][0]["ref"] = json!("bell.yaml|note.mp3");
        });
        assert_eq!(audio["diagnostics"][0]["code"], "UNSUPPORTED_ASSET");
        assert!(audio["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("png, jpg, jpeg, webp, or gif"));

        let duplicate = refuse(base.clone(), &|source| {
            source["assets"][1]["id"] = json!("cover");
        });
        assert_eq!(duplicate["diagnostics"][0]["code"], "DUPLICATE_ASSET");
        assert_eq!(duplicate["diagnostics"][0]["path"], "/assets/1/id");

        let missing = refuse(base, &|source| {
            source["references"][3]["id"] = json!("missing-cover");
        });
        assert_eq!(missing["diagnostics"][0]["code"], "UNKNOWN_REFERENCE");
        assert_eq!(missing["diagnostics"][0]["path"], "/references/3/id");
        let message = missing["diagnostics"][0]["message"].as_str().unwrap();
        assert!(message.contains("missing-cover"), "{message}");
        assert!(message.contains("not imported"), "{message}");
    }
}
