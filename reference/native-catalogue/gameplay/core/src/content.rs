//! YAML and JSON import/export for a saved authoring document and for the
//! places a scenario file already names.
//!
//! `authoring_v2` is the only rules format this importer accepts. Credits,
//! stable references, and asset file names the creator already wrote travel
//! with that document. They are not played seats, and this importer does not
//! fetch, copy, or invent them. An unknown format, a reference the document
//! does not already name, or an asset path that leaves the file is refused.
//! Nothing is imported in that case.
//!
//! A scenario file is a separate document. This reader keeps the id, title,
//! ruleset, credits, and places that file already names, including a feature's
//! id, name, and the text or words written on it, and the people that file
//! already names. A template id stays a reference. A missing start, an exit or
//! a person at a place the file does not name, a place nothing can reach, or a
//! feature or person without the name the file already gives is refused, and
//! nothing is imported. It does not fill a title, a ruleset, a kit row, or a
//! character. Dialogue keeps the lines the file already wrote. A blank line is
//! not authored, and a value that is not a line is not turned into one. A
//! feature check keeps the ability, target, and tag the file already wrote,
//! and a sound keeps its file name. Neither is invented, and the sound bytes
//! are not copied. A party member keeps the id, name, hit points, armour,
//! to-hit, damage, portrait file name, inventory refs, background, and look
//! the file already wrote. A missing hit-point total is not filled, a
//! template is not expanded, and a portrait is not copied. Dice keep the id
//! and faces the file already wrote, including a blank face. Sheet maps and
//! other authored sheet fields stay as the file wrote them; a missing map is
//! not filled. An encounter keeps the name, place, note, reward, and the
//! enemy fields the file already wrote, including attacks and an attack
//! choice. A missing hit-point total on an enemy stays missing, and a
//! missing damage formula is not invented. A reaction keeps the id, name,
//! cost, and defence the file already wrote. A missing cost or defence is
//! not filled. A journal entry keeps the text the file already wrote. An
//! entry with no text is left out, and a trigger that names something this
//! file did not is refused. A `journal_file` name is kept and the sibling
//! file is not opened. Other authored fields stay as the file wrote them; a
//! path key is refused. A fact keeps the text and the people the file
//! already names. An objective keeps the name the file already gives. An
//! item keeps the template id and does not gain an effect the file left out.
//! PDF extraction and pack conversion stay outside this reader: they would
//! write a scenario the file did not already contain.

use crate::compiler::Diagnostic;
use crate::model::{Presentation, Rules, Version, AUTHORING_FORMAT};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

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
    saved_report(parse_text(text))
}

/// Select the reader from the parsed mapping without a second YAML parser.
pub fn import_content(text: &str) -> String {
    match parse_text(text) {
        Ok(value) if value.get("format").is_some() => saved_report(Ok(value)),
        Ok(value) => scenario_report(Ok(value)),
        Err(errors) => refused(errors),
    }
}

fn saved_report(value: Result<Value, Vec<Diagnostic>>) -> String {
    match value.and_then(load) {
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
    let saved = match parse_text(&text).and_then(load) {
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

fn load(value: Value) -> Result<SavedContent, Vec<Diagnostic>> {
    let value = prepare(value)?;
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

fn sibling_file(file: &str, path: &str) -> Option<Diagnostic> {
    if file.contains('\\')
        || file.contains('/')
        || file.contains(':')
        || file.contains('\0')
        || file.contains('|')
        || !file_part_ok(file)
    {
        return Some(diagnostic(
            path,
            "UNSAFE_ASSET",
            format!(
                "journal file \"{file}\" leaves this document. Use a file name, not a path. This file was not imported."
            ),
        ));
    }
    let Some((stem, ext)) = file.rsplit_once('.') else {
        return Some(diagnostic(
            path,
            "UNSUPPORTED_ASSET",
            format!(
                "journal file \"{file}\" is not a YAML or JSON file. This file was not imported."
            ),
        ));
    };
    let ext = ext.to_ascii_lowercase();
    if stem.is_empty() || !matches!(ext.as_str(), "yaml" | "yml" | "json") {
        return Some(diagnostic(
            path,
            "UNSUPPORTED_ASSET",
            format!(
                "journal file \"{file}\" is not a YAML or JSON file. This file was not imported."
            ),
        ));
    }
    None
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

const SCENARIO_FIELDS: &[&str] = &[
    "id",
    "title",
    "ruleset",
    "description",
    "setup",
    "voice",
    "starting_location",
    "ending_location",
    "designer",
    "author",
    "publisher",
    "developer",
    "built_in",
    "locations",
    "npcs",
    "facts",
    "objectives",
    "items",
    "encounters",
    "journal",
    "party",
    "reactions",
    "art",
    "journal_file",
];
const PARTY_FIELDS: &[&str] = &[
    "id",
    "name",
    "hp",
    "max_hp",
    "ac",
    "to_hit",
    "damage",
    "portrait",
    "inventory",
    "background",
    "look",
    "dice",
];
const PARTY_MAPS: &[&str] = &[
    "skills",
    "abilities",
    "modifiers",
    "characteristics",
    "actions",
    "attributes",
    "stats",
    "effort",
    "ranks",
    "pools",
    "investigative",
    "general",
    "saves",
];
const PARTY_LISTS: &[&str] = &["aspects", "stunts", "traits", "powers"];
const DIE_FIELDS: &[&str] = &["id", "faces"];
const REACTION_FIELDS: &[&str] = &["id", "name", "cost", "defence"];
const ATTACK_FIELDS: &[&str] = &["id", "name", "damage"];
const ATTACK_CHOICE_FIELDS: &[&str] = &["die", "table"];
const ATTACK_ROW_FIELDS: &[&str] = &["range", "attack"];
const JOURNAL_FIELDS: &[&str] = &["id", "title", "text", "unlock", "expands"];
const UNLOCK_FIELDS: &[&str] = &[
    "on", "location", "item", "npc", "feature", "fact", "enemy", "stage",
];
const JOURNAL_TRIGGERS: &[&str] = &[
    "start",
    "enter",
    "read",
    "talk",
    "examine",
    "recall",
    "learn",
    "see_enemy",
    "defeat",
];
const ENCOUNTER_FIELDS: &[&str] = &[
    "id", "name", "trigger", "location", "note", "reward", "enemies",
];
const ENEMY_FIELDS: &[&str] = &[
    "id",
    "name",
    "template_id",
    "hp",
    "ac",
    "to_hit",
    "damage",
    "attacks",
    "attack_choice",
];
const ITEM_FIELDS: &[&str] = &["id", "name", "template_id", "kind", "at", "effect"];
const OBJECTIVE_FIELDS: &[&str] = &["name", "description", "requires_fact"];
const FACT_FIELDS: &[&str] = &["id", "text", "kind", "known_by"];
const FACT_KINDS: &[&str] = &["world", "gm_secret"];
const PERSON_FIELDS: &[&str] = &[
    "id",
    "name",
    "template_id",
    "personality",
    "motivations",
    "knowledge",
    "relationships",
    "location",
    "portrait",
    "lines",
];
const PLACE_FIELDS: &[&str] = &["id", "name", "description", "exits", "features"];
const FEATURE_FIELDS: &[&str] = &[
    "id",
    "name",
    "text",
    "description",
    "words",
    "check",
    "sounds",
];
const CHECK_FIELDS: &[&str] = &["ability", "dc", "partial", "tag"];
const SCENARIO_PROSE: &[&str] = &[
    "description",
    "setup",
    "voice",
    "ending_location",
    "designer",
    "author",
    "publisher",
    "developer",
];

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct FeatureCheck {
    ability: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dc: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    partial: Option<i64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    tag: String,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct PlaceFeature {
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    words: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    check: Option<FeatureCheck>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    sounds: BTreeMap<String, String>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct ScenarioPlace {
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    exits: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    features: Vec<PlaceFeature>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct ScenarioPerson {
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    template_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    personality: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    motivations: String,
    #[serde(default, skip_serializing_if = "knowledge_blank")]
    knowledge: Value,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    relationships: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    location: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    portrait: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    lines: BTreeMap<String, String>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct SavedScenario {
    id: String,
    title: String,
    ruleset: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    designer: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    publisher: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    developer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    built_in: Option<bool>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    setup: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    voice: String,
    starting_location: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    ending_location: String,
    locations: Vec<ScenarioPlace>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    npcs: Vec<ScenarioPerson>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    facts: Vec<ScenarioFact>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    objectives: Vec<ScenarioObjective>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    items: Vec<ScenarioItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    encounters: Vec<ScenarioEncounter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    journal: Vec<JournalEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    party: Vec<PartyMember>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    reactions: Vec<ScenarioReaction>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    art: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    journal_file: String,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct PartyMember {
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max_hp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ac: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    to_hit: Option<i64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    damage: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    portrait: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    inventory: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    background: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    look: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dice: Vec<PartyDie>,
    #[serde(flatten)]
    sheet: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct PartyDie {
    id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    faces: Vec<Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct ScenarioReaction {
    id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cost: Option<BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    defence: Option<i64>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct JournalUnlock {
    on: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    location: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    item: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    npc: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    feature: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    fact: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    enemy: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stage: Option<i64>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct JournalEntry {
    id: String,
    text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unlock: Option<JournalUnlock>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    expands: String,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct ScenarioEnemy {
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    template_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ac: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    to_hit: Option<i64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    damage: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    attacks: Vec<EnemyAttack>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attack_choice: Option<AttackChoice>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct EnemyAttack {
    id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    damage: String,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct AttackChoice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    die: Option<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    table: Vec<AttackChoiceRow>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct AttackChoiceRow {
    #[serde(default, skip_serializing_if = "Value::is_null")]
    range: Value,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    attack: String,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct ScenarioEncounter {
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    trigger: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    location: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    note: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    reward: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    enemies: Vec<ScenarioEnemy>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct ScenarioItem {
    id: String,
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    template_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    at: String,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    effect: Value,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct ScenarioObjective {
    name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    requires_fact: String,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum FactKind {
    World,
    GmSecret,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
struct ScenarioFact {
    id: String,
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<FactKind>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    known_by: Vec<String>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

/// Read a YAML or JSON scenario and keep the places it already names.
pub fn import_scenario(text: &str) -> String {
    scenario_report(parse_text(text))
}

fn scenario_report(value: Result<Value, Vec<Diagnostic>>) -> String {
    match value.and_then(load_scenario) {
        Ok(document) => serde_json::to_string(&json!({
            "ok": true,
            "document": document,
        }))
        .expect("scenario import report"),
        Err(diagnostics) => refused(diagnostics),
    }
}

/// Write a scenario previously returned by [`import_scenario`]. `encoding` is `json` or `yaml`.
pub fn export_scenario(document: &str, encoding: &str) -> String {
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
                format!("could not read the scenario as JSON: {err} Nothing was exported."),
            )])
        }
    };
    let text = serde_json::to_string(&value).expect("scenario json");
    let saved = match parse_text(&text).and_then(load_scenario) {
        Ok(saved) => saved,
        Err(diagnostics) => return refused(diagnostics),
    };
    let body = match encoding {
        "json" => serde_json::to_string(&saved).map_err(|err| err.to_string()),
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
        .expect("scenario export report"),
        Err(err) => refused(vec![diagnostic(
            "/",
            "EXPORT_FAILED",
            format!("could not write {encoding}: {err} Nothing was exported."),
        )]),
    }
}

fn load_scenario(value: Value) -> Result<SavedScenario, Vec<Diagnostic>> {
    let mut value = value;
    if let Some(problem) = scenario_shape(&mut value) {
        return Err(vec![problem]);
    }
    let document: SavedScenario =
        serde_json::from_value(value).map_err(|err| vec![invalid_document(&err)])?;
    let problems = scenario_links(&document);
    if !problems.is_empty() {
        return Err(problems);
    }
    Ok(document)
}

fn scenario_shape(value: &mut Value) -> Option<Diagnostic> {
    if !value.is_object() {
        return Some(diagnostic(
            "/",
            "INVALID_DOCUMENT",
            "a scenario must be a mapping. This file was not imported.",
        ));
    }
    let object = value.as_object_mut().expect("mapping");
    if let Some(problem) = kept_fields(object, SCENARIO_FIELDS, "") {
        return Some(problem);
    }
    for key in ["id", "title", "ruleset", "starting_location"]
        .into_iter()
        .chain(SCENARIO_PROSE.iter().copied())
    {
        trim_string(object, key);
        drop_if_null(object, key);
    }
    if let Some(problem) = required_text(
        object,
        "id",
        "missing id. Name the scenario this file already is. This file was not imported.",
    ) {
        return Some(problem);
    }
    if let Some(problem) = required_text(
        object,
        "title",
        "missing title. Keep the title this file already uses. This file was not imported.",
    ) {
        return Some(problem);
    }
    if let Some(problem) = required_text(
        object,
        "ruleset",
        "missing ruleset. Name the ruleset this file already uses. This file was not imported.",
    ) {
        return Some(problem);
    }
    if let Some(problem) = required_text(
        object,
        "starting_location",
        "missing starting_location. Name a place this file already contains. This file was not imported.",
    ) {
        return Some(problem);
    }
    for key in SCENARIO_PROSE {
        if let Some(problem) = optional_text(object, key, "") {
            return Some(problem);
        }
        drop_if_blank(object, key);
    }
    drop_if_null(object, "built_in");
    if let Some(problem) = optional_bool(object, "built_in") {
        return Some(problem);
    }
    for key in ["art", "journal_file"] {
        trim_string(object, key);
        drop_if_null(object, key);
        if let Some(problem) = optional_text(object, key, "") {
            return Some(problem);
        }
        drop_if_blank(object, key);
    }
    if let Some(art) = object.get("art").and_then(Value::as_str) {
        if let Some(problem) = asset_ref("image", art, "/art") {
            return Some(problem);
        }
    }
    if let Some(journal_file) = object.get("journal_file").and_then(Value::as_str) {
        if let Some(problem) = sibling_file(journal_file, "/journal_file") {
            return Some(problem);
        }
    }
    if let Some(problem) = place_list(object) {
        return Some(problem);
    }
    if let Some(problem) = person_list(object) {
        return Some(problem);
    }
    if let Some(problem) = fact_list(object) {
        return Some(problem);
    }
    if let Some(problem) = objective_list(object) {
        return Some(problem);
    }
    if let Some(problem) = item_list(object) {
        return Some(problem);
    }
    if let Some(problem) = encounter_list(object) {
        return Some(problem);
    }
    if let Some(problem) = journal_list(object) {
        return Some(problem);
    }
    if let Some(problem) = party_list(object) {
        return Some(problem);
    }
    reaction_list(object)
}

fn place_list(object: &mut Map<String, Value>) -> Option<Diagnostic> {
    let Some(locations) = object.get_mut("locations") else {
        return Some(diagnostic(
            "/locations",
            "MISSING_FIELD",
            "missing locations. Name the places this file already contains. This file was not imported.",
        ));
    };
    if locations.is_null() {
        return Some(diagnostic(
            "/locations",
            "MISSING_FIELD",
            "missing locations. Name the places this file already contains. This file was not imported.",
        ));
    }
    let Some(rows) = locations.as_array_mut() else {
        return Some(diagnostic(
            "/locations",
            "INVALID_PLACE",
            "locations must be a list of places. This file was not imported.",
        ));
    };
    if rows.is_empty() {
        return Some(diagnostic(
            "/locations",
            "MISSING_FIELD",
            "missing locations. Name the places this file already contains. This file was not imported.",
        ));
    }
    let mut seen = BTreeSet::new();
    for (index, row) in rows.iter_mut().enumerate() {
        let path = format!("/locations/{index}");
        let Some(place) = row.as_object_mut() else {
            return Some(diagnostic(
                &path,
                "INVALID_PLACE",
                "each place needs an id and a name. This file was not imported.",
            ));
        };
        if let Some(problem) = kept_fields(place, PLACE_FIELDS, &path) {
            return Some(problem);
        }
        for key in ["id", "name", "description"] {
            trim_string(place, key);
            drop_if_null(place, key);
        }
        if let Some(problem) = required_text(
            place,
            "id",
            "each place needs an id. This file was not imported.",
        ) {
            return Some(at_path(&path, problem));
        }
        if let Some(problem) = required_text(
            place,
            "name",
            "each place needs the name this file already gives. This file was not imported.",
        ) {
            return Some(at_path(&path, problem));
        }
        if let Some(problem) = optional_text(place, "description", &path) {
            return Some(problem);
        }
        drop_if_blank(place, "description");
        let id = place.get("id").and_then(Value::as_str).unwrap_or("");
        if !seen.insert(id.to_string()) {
            return Some(diagnostic(
                &format!("{path}/id"),
                "DUPLICATE_PLACE",
                format!(
                    "duplicate place id \"{id}\". Keep the id this document already uses. This file was not imported."
                ),
            ));
        }
        if let Some(problem) = exit_list(place, &path) {
            return Some(problem);
        }
        if let Some(problem) = feature_list(place, &path) {
            return Some(problem);
        }
    }
    None
}

fn exit_list(place: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    drop_if_null(place, "exits");
    let exits = place.get_mut("exits")?;
    let Some(rows) = exits.as_array_mut() else {
        return Some(diagnostic(
            &format!("{path}/exits"),
            "INVALID_PLACE",
            "exits must be a list of place ids. This file was not imported.",
        ));
    };
    for (index, exit) in rows.iter_mut().enumerate() {
        let trimmed = match exit.as_str() {
            Some(name) => name.trim().to_string(),
            None => {
                return Some(diagnostic(
                    &format!("{path}/exits/{index}"),
                    "INVALID_PLACE",
                    "each exit must name a place. This file was not imported.",
                ))
            }
        };
        if trimmed.is_empty() {
            return Some(diagnostic(
                &format!("{path}/exits/{index}"),
                "INVALID_PLACE",
                "each exit must name a place. This file was not imported.",
            ));
        }
        *exit = json!(trimmed);
    }
    None
}

fn feature_list(place: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    drop_if_null(place, "features");
    let features = place.get_mut("features")?;
    let Some(rows) = features.as_array_mut() else {
        return Some(diagnostic(
            &format!("{path}/features"),
            "INVALID_FEATURE",
            "features must be a list. This file was not imported.",
        ));
    };
    let mut seen = BTreeSet::new();
    for (index, row) in rows.iter_mut().enumerate() {
        let feature_path = format!("{path}/features/{index}");
        let Some(feature) = row.as_object_mut() else {
            return Some(diagnostic(
                &feature_path,
                "INVALID_FEATURE",
                "each feature needs an id and a name. This file was not imported.",
            ));
        };
        if let Some(problem) = kept_fields(feature, FEATURE_FIELDS, &feature_path) {
            return Some(problem);
        }
        for key in ["id", "name", "text", "description"] {
            trim_string(feature, key);
            drop_if_null(feature, key);
        }
        if let Some(problem) = required_text(
            feature,
            "id",
            "each feature needs an id. This file was not imported.",
        ) {
            return Some(at_path(&feature_path, problem));
        }
        if let Some(problem) = required_text(
            feature,
            "name",
            "each feature needs the name this file already gives. This file was not imported.",
        ) {
            return Some(at_path(&feature_path, problem));
        }
        for key in ["text", "description"] {
            if let Some(problem) = optional_text(feature, key, &feature_path) {
                return Some(problem);
            }
            drop_if_blank(feature, key);
        }
        let id = feature.get("id").and_then(Value::as_str).unwrap_or("");
        if !seen.insert(id.to_string()) {
            return Some(diagnostic(
                &format!("{feature_path}/id"),
                "DUPLICATE_FEATURE",
                format!(
                    "duplicate feature id \"{id}\". Keep the id this place already uses. This file was not imported."
                ),
            ));
        }
        if let Some(problem) = word_list(feature, &feature_path) {
            return Some(problem);
        }
        if let Some(problem) = feature_check(feature, &feature_path) {
            return Some(problem);
        }
        if let Some(problem) = feature_sounds(feature, &feature_path) {
            return Some(problem);
        }
    }
    None
}

fn feature_check(feature: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    drop_if_null(feature, "check");
    let check = feature.get_mut("check")?;
    let Some(object) = check.as_object_mut() else {
        return Some(diagnostic(
            &format!("{path}/check"),
            "INVALID_FEATURE",
            "a check must be the ability this file already names. This file was not imported.",
        ));
    };
    let check_path = format!("{path}/check");
    if let Some(problem) = kept_fields(object, CHECK_FIELDS, &check_path) {
        return Some(problem);
    }
    for key in ["ability", "tag"] {
        trim_string(object, key);
        drop_if_null(object, key);
    }
    if let Some(problem) = required_text(
        object,
        "ability",
        "a check needs the ability this file already names. This file was not imported.",
    ) {
        return Some(at_path(&check_path, problem));
    }
    if let Some(problem) = optional_text(object, "tag", &check_path) {
        return Some(problem);
    }
    drop_if_blank(object, "tag");
    for key in ["dc", "partial"] {
        drop_if_null(object, key);
        if let Some(problem) = optional_whole(object, key, &check_path, "INVALID_FEATURE") {
            return Some(problem);
        }
    }
    None
}

fn feature_sounds(feature: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    drop_if_null(feature, "sounds");
    let empty = {
        let sounds = feature.get_mut("sounds")?;
        let Some(map) = sounds.as_object_mut() else {
            return Some(diagnostic(
                &format!("{path}/sounds"),
                "INVALID_FEATURE",
                "sounds must name the files this feature already uses. This file was not imported.",
            ));
        };
        let keys: Vec<String> = map.keys().cloned().collect();
        let mut kept = Map::new();
        for key in keys {
            let name = key.trim();
            if name.is_empty() {
                return Some(diagnostic(
                    &format!("{path}/sounds"),
                    "MISSING_FIELD",
                    "each sound needs the name this file already gives. This file was not imported.",
                ));
            }
            if kept.contains_key(name) {
                return Some(diagnostic(
                    &format!("{path}/sounds/{name}"),
                    "DUPLICATE_SOUND",
                    format!(
                        "duplicate sound \"{name}\". Keep the name this file already uses. This file was not imported."
                    ),
                ));
            }
            let Some(Value::String(file)) = map.get(&key) else {
                return Some(diagnostic(
                    &format!("{path}/sounds/{name}"),
                    "INVALID_FEATURE",
                    "each sound must name a file this document already has. This file was not imported.",
                ));
            };
            let file = file.trim();
            if file.is_empty() {
                continue;
            }
            if let Some(problem) = asset_ref("audio", file, &format!("{path}/sounds/{name}")) {
                return Some(problem);
            }
            kept.insert(name.to_string(), json!(file));
        }
        if kept.is_empty() {
            true
        } else {
            *sounds = Value::Object(kept);
            false
        }
    };
    if empty {
        feature.remove("sounds");
    }
    None
}

fn optional_whole(
    object: &Map<String, Value>,
    key: &str,
    path: &str,
    code: &'static str,
) -> Option<Diagnostic> {
    match object.get(key) {
        None => None,
        Some(value) if value.as_i64().is_some() => None,
        _ => Some(diagnostic(
            &format!("{path}/{key}"),
            code,
            format!(
                "\"{key}\" must be a whole number this file already gives. This file was not imported."
            ),
        )),
    }
}

fn word_list(feature: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    drop_if_null(feature, "words");
    let words = feature.get_mut("words")?;
    let Some(rows) = words.as_array_mut() else {
        return Some(diagnostic(
            &format!("{path}/words"),
            "INVALID_FEATURE",
            "words must be a list of the words this file already gives. This file was not imported.",
        ));
    };
    for (index, word) in rows.iter_mut().enumerate() {
        let trimmed =
            match word.as_str() {
                Some(text) => text.trim().to_string(),
                None => return Some(diagnostic(
                    &format!("{path}/words/{index}"),
                    "INVALID_FEATURE",
                    "each word must be text this file already gives. This file was not imported.",
                )),
            };
        if trimmed.is_empty() {
            return Some(diagnostic(
                &format!("{path}/words/{index}"),
                "INVALID_FEATURE",
                "each word must be text this file already gives. This file was not imported.",
            ));
        }
        *word = json!(trimmed);
    }
    None
}

fn person_list(object: &mut Map<String, Value>) -> Option<Diagnostic> {
    drop_if_null(object, "npcs");
    let npcs = object.get_mut("npcs")?;
    let Some(rows) = npcs.as_array_mut() else {
        return Some(diagnostic(
            "/npcs",
            "INVALID_PERSON",
            "npcs must be a list of people. This file was not imported.",
        ));
    };
    let mut seen = BTreeSet::new();
    for (index, row) in rows.iter_mut().enumerate() {
        let path = format!("/npcs/{index}");
        let Some(person) = row.as_object_mut() else {
            return Some(diagnostic(
                &path,
                "INVALID_PERSON",
                "each person needs an id and a name. This file was not imported.",
            ));
        };
        if let Some(problem) = kept_fields(person, PERSON_FIELDS, &path) {
            return Some(problem);
        }
        for key in [
            "id",
            "name",
            "template_id",
            "personality",
            "motivations",
            "location",
            "portrait",
        ] {
            trim_string(person, key);
            drop_if_null(person, key);
        }
        if let Some(problem) = required_text(
            person,
            "id",
            "each person needs an id. This file was not imported.",
        ) {
            return Some(at_path(&path, problem));
        }
        if let Some(problem) = required_text(
            person,
            "name",
            "each person needs the name this file already gives. This file was not imported.",
        ) {
            return Some(at_path(&path, problem));
        }
        for key in [
            "template_id",
            "personality",
            "motivations",
            "location",
            "portrait",
        ] {
            if let Some(problem) = optional_text(person, key, &path) {
                return Some(problem);
            }
            drop_if_blank(person, key);
        }
        let id = person.get("id").and_then(Value::as_str).unwrap_or("");
        if !seen.insert(id.to_string()) {
            return Some(diagnostic(
                &format!("{path}/id"),
                "DUPLICATE_PERSON",
                format!(
                    "duplicate person id \"{id}\". Keep the id this document already uses. This file was not imported."
                ),
            ));
        }
        if let Some(portrait) = person.get("portrait").and_then(Value::as_str) {
            if let Some(problem) = asset_ref("image", portrait, &format!("{path}/portrait")) {
                return Some(problem);
            }
        }
        if let Some(problem) = person_knowledge(person, &path) {
            return Some(problem);
        }
        if let Some(problem) = prose_lines(person, "relationships", &path, "INVALID_PERSON") {
            return Some(problem);
        }
        if let Some(problem) = dialogue_lines(person, &path) {
            return Some(problem);
        }
    }
    None
}

fn dialogue_lines(person: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    drop_if_null(person, "lines");
    let lines = person.get_mut("lines")?;
    let Some(map) = lines.as_object_mut() else {
        return Some(diagnostic(
            &format!("{path}/lines"),
            "INVALID_PERSON",
            "lines must be the lines this file already gives. This file was not imported.",
        ));
    };
    let keys: Vec<String> = map.keys().cloned().collect();
    let mut spoken = Map::new();
    for key in keys {
        let topic = key.trim();
        if topic.is_empty() {
            return Some(diagnostic(
                &format!("{path}/lines"),
                "MISSING_FIELD",
                "each line needs the name this file already gives. This file was not imported.",
            ));
        }
        if spoken.contains_key(topic) {
            return Some(diagnostic(
                &format!("{path}/lines/{topic}"),
                "DUPLICATE_LINE",
                format!(
                    "duplicate line \"{topic}\". Keep the line this file already wrote. This file was not imported."
                ),
            ));
        }
        if let Some(Value::String(text)) = map.get(&key) {
            let text = text.trim();
            if !text.is_empty() {
                spoken.insert(topic.to_string(), json!(text));
            }
        }
    }
    if spoken.is_empty() {
        person.remove("lines");
    } else {
        *lines = Value::Object(spoken);
    }
    None
}

fn knowledge_blank(value: &Value) -> bool {
    value.is_null()
        || value.as_str().is_some_and(str::is_empty)
        || value.as_array().is_some_and(Vec::is_empty)
}

fn person_knowledge(person: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    drop_if_null(person, "knowledge");
    match person.get("knowledge") {
        None => None,
        Some(Value::String(_)) => {
            trim_string(person, "knowledge");
            if let Some(problem) = optional_text(person, "knowledge", path) {
                return Some(problem);
            }
            drop_if_blank(person, "knowledge");
            None
        }
        Some(Value::Array(_)) => prose_lines(person, "knowledge", path, "INVALID_PERSON"),
        Some(_) => Some(diagnostic(
            &format!("{path}/knowledge"),
            "INVALID_PERSON",
            "knowledge must be the lines this file already gives. This file was not imported.",
        )),
    }
}

fn prose_lines(
    object: &mut Map<String, Value>,
    key: &str,
    path: &str,
    code: &'static str,
) -> Option<Diagnostic> {
    drop_if_null(object, key);
    let lines = object.get_mut(key)?;
    let Some(rows) = lines.as_array_mut() else {
        return Some(diagnostic(
            &format!("{path}/{key}"),
            code,
            format!(
                "{key} must be a list of the lines this file already gives. This file was not imported."
            ),
        ));
    };
    for (index, line) in rows.iter_mut().enumerate() {
        let trimmed = match line.as_str() {
            Some(text) => text.trim().to_string(),
            None => {
                return Some(diagnostic(
                    &format!("{path}/{key}/{index}"),
                    code,
                    format!(
                        "each {key} line must be text this file already gives. This file was not imported."
                    ),
                ))
            }
        };
        if trimmed.is_empty() {
            return Some(diagnostic(
                &format!("{path}/{key}/{index}"),
                code,
                format!(
                    "each {key} line must be text this file already gives. This file was not imported."
                ),
            ));
        }
        *line = json!(trimmed);
    }
    None
}

fn fact_list(object: &mut Map<String, Value>) -> Option<Diagnostic> {
    drop_if_null(object, "facts");
    let facts = object.get_mut("facts")?;
    let Some(rows) = facts.as_array_mut() else {
        return Some(diagnostic(
            "/facts",
            "INVALID_FACT",
            "facts must be a list. This file was not imported.",
        ));
    };
    let mut seen = BTreeSet::new();
    for (index, row) in rows.iter_mut().enumerate() {
        let path = format!("/facts/{index}");
        let Some(fact) = row.as_object_mut() else {
            return Some(diagnostic(
                &path,
                "INVALID_FACT",
                "each fact needs an id and the text this file already gives. This file was not imported.",
            ));
        };
        if let Some(problem) = kept_fields(fact, FACT_FIELDS, &path) {
            return Some(problem);
        }
        for key in ["id", "text", "kind"] {
            trim_string(fact, key);
            drop_if_null(fact, key);
        }
        if let Some(problem) = required_text(
            fact,
            "id",
            "each fact needs an id. This file was not imported.",
        ) {
            return Some(at_path(&path, problem));
        }
        if let Some(problem) = required_text(
            fact,
            "text",
            "each fact needs the text this file already gives. This file was not imported.",
        ) {
            return Some(at_path(&path, problem));
        }
        drop_if_blank(fact, "text");
        if let Some(problem) = optional_text(fact, "kind", &path) {
            return Some(problem);
        }
        drop_if_blank(fact, "kind");
        match fact.get("kind").and_then(Value::as_str) {
            None => {}
            Some(kind) if FACT_KINDS.contains(&kind) => {}
            Some(_) => {
                return Some(diagnostic(
                    &format!("{path}/kind"),
                    "UNSUPPORTED_FACT",
                    "unsupported fact kind. Use world or gm_secret. This file was not imported.",
                ));
            }
        }
        let id = fact.get("id").and_then(Value::as_str).unwrap_or("");
        if !seen.insert(id.to_string()) {
            return Some(diagnostic(
                &format!("{path}/id"),
                "DUPLICATE_FACT",
                format!(
                    "duplicate fact id \"{id}\". Keep the id this document already uses. This file was not imported."
                ),
            ));
        }
        if let Some(problem) = prose_lines(fact, "known_by", &path, "INVALID_FACT") {
            return Some(problem);
        }
    }
    None
}

fn objective_list(object: &mut Map<String, Value>) -> Option<Diagnostic> {
    drop_if_null(object, "objectives");
    let objectives = object.get_mut("objectives")?;
    let Some(rows) = objectives.as_array_mut() else {
        return Some(diagnostic(
            "/objectives",
            "INVALID_OBJECTIVE",
            "objectives must be a list. This file was not imported.",
        ));
    };
    let mut seen = BTreeSet::new();
    for (index, row) in rows.iter_mut().enumerate() {
        let path = format!("/objectives/{index}");
        let Some(aim) = row.as_object_mut() else {
            return Some(diagnostic(
                &path,
                "INVALID_OBJECTIVE",
                "each objective needs the name this file already gives. This file was not imported.",
            ));
        };
        if let Some(problem) = kept_fields(aim, OBJECTIVE_FIELDS, &path) {
            return Some(problem);
        }
        for key in ["name", "description", "requires_fact"] {
            trim_string(aim, key);
            drop_if_null(aim, key);
        }
        if let Some(problem) = required_text(
            aim,
            "name",
            "each objective needs the name this file already gives. This file was not imported.",
        ) {
            return Some(at_path(&path, problem));
        }
        for key in ["description", "requires_fact"] {
            if let Some(problem) = optional_text(aim, key, &path) {
                return Some(problem);
            }
            drop_if_blank(aim, key);
        }
        let name = aim.get("name").and_then(Value::as_str).unwrap_or("");
        if !seen.insert(name.to_string()) {
            return Some(diagnostic(
                &format!("{path}/name"),
                "DUPLICATE_OBJECTIVE",
                format!(
                    "duplicate objective name \"{name}\". Keep the name this document already uses. This file was not imported."
                ),
            ));
        }
    }
    None
}

fn item_list(object: &mut Map<String, Value>) -> Option<Diagnostic> {
    drop_if_null(object, "items");
    let items = object.get_mut("items")?;
    let Some(rows) = items.as_array_mut() else {
        return Some(diagnostic(
            "/items",
            "INVALID_ITEM",
            "items must be a list. This file was not imported.",
        ));
    };
    let mut seen = BTreeSet::new();
    for (index, row) in rows.iter_mut().enumerate() {
        let path = format!("/items/{index}");
        let Some(item) = row.as_object_mut() else {
            return Some(diagnostic(
                &path,
                "INVALID_ITEM",
                "each item needs an id and a name. This file was not imported.",
            ));
        };
        if let Some(problem) = kept_fields(item, ITEM_FIELDS, &path) {
            return Some(problem);
        }
        for key in ["id", "name", "template_id", "kind", "at"] {
            trim_string(item, key);
            drop_if_null(item, key);
        }
        if let Some(problem) = required_text(
            item,
            "id",
            "each item needs an id. This file was not imported.",
        ) {
            return Some(at_path(&path, problem));
        }
        if let Some(problem) = required_text(
            item,
            "name",
            "each item needs the name this file already gives. This file was not imported.",
        ) {
            return Some(at_path(&path, problem));
        }
        for key in ["template_id", "kind", "at"] {
            if let Some(problem) = optional_text(item, key, &path) {
                return Some(problem);
            }
            drop_if_blank(item, key);
        }
        drop_if_null(item, "effect");
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        if !seen.insert(id.to_string()) {
            return Some(diagnostic(
                &format!("{path}/id"),
                "DUPLICATE_ITEM",
                format!(
                    "duplicate item id \"{id}\". Keep the id this document already uses. This file was not imported."
                ),
            ));
        }
    }
    None
}

fn encounter_list(object: &mut Map<String, Value>) -> Option<Diagnostic> {
    drop_if_null(object, "encounters");
    let encounters = object.get_mut("encounters")?;
    let Some(rows) = encounters.as_array_mut() else {
        return Some(diagnostic(
            "/encounters",
            "INVALID_ENCOUNTER",
            "encounters must be a list. This file was not imported.",
        ));
    };
    let mut seen = BTreeSet::new();
    for (index, row) in rows.iter_mut().enumerate() {
        let path = format!("/encounters/{index}");
        let Some(encounter) = row.as_object_mut() else {
            return Some(diagnostic(
                &path,
                "INVALID_ENCOUNTER",
                "each encounter needs an id and a name. This file was not imported.",
            ));
        };
        if let Some(problem) = kept_fields(encounter, ENCOUNTER_FIELDS, &path) {
            return Some(problem);
        }
        for key in ["id", "name", "trigger", "location", "note"] {
            trim_string(encounter, key);
            drop_if_null(encounter, key);
        }
        if let Some(problem) = required_text(
            encounter,
            "id",
            "each encounter needs an id. This file was not imported.",
        ) {
            return Some(at_path(&path, problem));
        }
        if let Some(problem) = required_text(
            encounter,
            "name",
            "each encounter needs the name this file already gives. This file was not imported.",
        ) {
            return Some(at_path(&path, problem));
        }
        for key in ["trigger", "location", "note"] {
            if let Some(problem) = optional_text(encounter, key, &path) {
                return Some(problem);
            }
            drop_if_blank(encounter, key);
        }
        let id = encounter.get("id").and_then(Value::as_str).unwrap_or("");
        if !seen.insert(id.to_string()) {
            return Some(diagnostic(
                &format!("{path}/id"),
                "DUPLICATE_ENCOUNTER",
                format!(
                    "duplicate encounter id \"{id}\". Keep the id this document already uses. This file was not imported."
                ),
            ));
        }
        if let Some(problem) = reward_list(encounter, &path) {
            return Some(problem);
        }
        if let Some(problem) = enemy_list(encounter, &path) {
            return Some(problem);
        }
    }
    None
}

fn reward_list(encounter: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    drop_if_null(encounter, "reward");
    let empty = {
        let reward = encounter.get_mut("reward")?;
        let Some(rows) = reward.as_array_mut() else {
            return Some(diagnostic(
            &format!("{path}/reward"),
            "INVALID_ENCOUNTER",
            "reward must be a list of the lines this file already gives. This file was not imported.",
        ));
        };
        for (index, line) in rows.iter_mut().enumerate() {
            let trimmed = match line.as_str() {
                Some(text) => text.trim().to_string(),
                None => return Some(diagnostic(
                    &format!("{path}/reward/{index}"),
                    "INVALID_ENCOUNTER",
                    "each reward must be text this file already gives. This file was not imported.",
                )),
            };
            if trimmed.is_empty() {
                return Some(diagnostic(
                &format!("{path}/reward/{index}"),
                "MISSING_FIELD",
                "each reward needs the text this file already gives. This file was not imported.",
            ));
            }
            *line = json!(trimmed);
        }
        rows.is_empty()
    };
    if empty {
        encounter.remove("reward");
    }
    None
}

fn enemy_list(encounter: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    drop_if_null(encounter, "enemies");
    let empty = {
        let enemies = encounter.get_mut("enemies")?;
        let Some(rows) = enemies.as_array_mut() else {
            return Some(diagnostic(
                &format!("{path}/enemies"),
                "INVALID_ENCOUNTER",
                "enemies must be a list. This file was not imported.",
            ));
        };
        let mut seen = BTreeSet::new();
        for (index, row) in rows.iter_mut().enumerate() {
            let enemy_path = format!("{path}/enemies/{index}");
            let Some(enemy) = row.as_object_mut() else {
                return Some(diagnostic(
                &enemy_path,
                "INVALID_ENCOUNTER",
                "each enemy needs the name this file already gives. This file was not imported.",
            ));
            };
            if let Some(problem) = kept_fields(enemy, ENEMY_FIELDS, &enemy_path) {
                return Some(problem);
            }
            for key in ["id", "name", "template_id", "damage"] {
                trim_string(enemy, key);
                drop_if_null(enemy, key);
            }
            if let Some(problem) = required_text(
                enemy,
                "name",
                "each enemy needs the name this file already gives. This file was not imported.",
            ) {
                return Some(at_path(&enemy_path, problem));
            }
            for key in ["id", "template_id", "damage"] {
                if let Some(problem) = optional_text(enemy, key, &enemy_path) {
                    return Some(problem);
                }
                drop_if_blank(enemy, key);
            }
            for key in ["hp", "ac", "to_hit"] {
                drop_if_null(enemy, key);
                if let Some(problem) = optional_whole(enemy, key, &enemy_path, "INVALID_ENCOUNTER")
                {
                    return Some(problem);
                }
            }
            if let Some(id) = enemy.get("id").and_then(Value::as_str) {
                if !seen.insert(id.to_string()) {
                    return Some(diagnostic(
                    &format!("{enemy_path}/id"),
                    "DUPLICATE_ENEMY",
                    format!(
                        "duplicate enemy id \"{id}\". Keep the id this encounter already uses. This file was not imported."
                    ),
                ));
                }
            }
            if let Some(problem) = enemy_attacks(enemy, &enemy_path) {
                return Some(problem);
            }
        }
        rows.is_empty()
    };
    if empty {
        encounter.remove("enemies");
    }
    None
}

fn journal_list(object: &mut Map<String, Value>) -> Option<Diagnostic> {
    drop_if_null(object, "journal");
    let kept = {
        let journal = object.get_mut("journal")?;
        let Some(rows) = journal.as_array_mut() else {
            return Some(diagnostic(
            "/journal",
            "INVALID_JOURNAL",
            "journal must be a list of the entries this file already gives. This file was not imported.",
        ));
        };
        let mut seen = BTreeSet::new();
        let mut kept = Vec::new();
        for (index, row) in rows.iter_mut().enumerate() {
            let path = format!("/journal/{index}");
            let Some(entry) = row.as_object_mut() else {
                return Some(diagnostic(
                &path,
                "INVALID_JOURNAL",
                "each journal entry needs an id and the text this file already gives. This file was not imported.",
            ));
            };
            if let Some(problem) = kept_fields(entry, JOURNAL_FIELDS, &path) {
                return Some(problem);
            }
            for key in ["id", "title", "text", "expands"] {
                trim_string(entry, key);
                drop_if_null(entry, key);
            }
            if let Some(problem) = required_text(
                entry,
                "id",
                "each journal entry needs an id. This file was not imported.",
            ) {
                return Some(at_path(&path, problem));
            }
            for key in ["title", "expands"] {
                if let Some(problem) = optional_text(entry, key, &path) {
                    return Some(problem);
                }
                drop_if_blank(entry, key);
            }
            if let Some(problem) = optional_text(entry, "text", &path) {
                return Some(problem);
            }
            let id = entry.get("id").and_then(Value::as_str).unwrap_or("");
            if !seen.insert(id.to_string()) {
                return Some(diagnostic(
                &format!("{path}/id"),
                "DUPLICATE_JOURNAL",
                format!(
                    "duplicate journal id \"{id}\". Keep the id this document already uses. This file was not imported."
                ),
            ));
            }
            if let Some(problem) = journal_unlock(entry, &path) {
                return Some(problem);
            }
            let text = entry
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if text.is_empty() {
                continue;
            }
            if let Some(Value::String(body)) = entry.get_mut("text") {
                *body = text;
            }
            kept.push(Value::Object(entry.clone()));
        }
        kept
    };
    if kept.is_empty() {
        object.remove("journal");
    } else if let Some(journal) = object.get_mut("journal") {
        *journal = Value::Array(kept);
    }
    None
}

fn party_list(object: &mut Map<String, Value>) -> Option<Diagnostic> {
    drop_if_null(object, "party");
    let empty = {
        let party = object.get_mut("party")?;
        let Some(rows) = party.as_array_mut() else {
            return Some(diagnostic(
                "/party",
                "INVALID_PARTY",
                "party must be a list of the members this file already names. This file was not imported.",
            ));
        };
        let mut seen = BTreeSet::new();
        for (index, row) in rows.iter_mut().enumerate() {
            let path = format!("/party/{index}");
            let Some(member) = row.as_object_mut() else {
                return Some(diagnostic(
                    &path,
                    "INVALID_PARTY",
                    "each party member needs an id and a name. This file was not imported.",
                ));
            };
            for key in ["id", "name", "damage", "portrait", "background", "look"] {
                trim_string(member, key);
                drop_if_null(member, key);
            }
            if let Some(problem) = required_text(
                member,
                "id",
                "each party member needs an id. This file was not imported.",
            ) {
                return Some(at_path(&path, problem));
            }
            if let Some(problem) = required_text(
                member,
                "name",
                "each party member needs the name this file already gives. This file was not imported.",
            ) {
                return Some(at_path(&path, problem));
            }
            for key in ["damage", "portrait", "background", "look"] {
                if let Some(problem) = optional_text(member, key, &path) {
                    return Some(problem);
                }
                drop_if_blank(member, key);
            }
            for key in ["hp", "max_hp", "ac", "to_hit"] {
                drop_if_null(member, key);
                if let Some(problem) = optional_whole(member, key, &path, "INVALID_PARTY") {
                    return Some(problem);
                }
            }
            let id = member.get("id").and_then(Value::as_str).unwrap_or("");
            if !seen.insert(id.to_string()) {
                return Some(diagnostic(
                    &format!("{path}/id"),
                    "DUPLICATE_PARTY",
                    format!(
                        "duplicate party id \"{id}\". Keep the id this document already uses. This file was not imported."
                    ),
                ));
            }
            if let Some(portrait) = member.get("portrait").and_then(Value::as_str) {
                if let Some(problem) = asset_ref("image", portrait, &format!("{path}/portrait")) {
                    return Some(problem);
                }
            }
            if let Some(problem) = inventory_list(member, &path) {
                return Some(problem);
            }
            if let Some(problem) = party_dice(member, &path) {
                return Some(problem);
            }
            if let Some(problem) = party_sheet(member, &path) {
                return Some(problem);
            }
        }
        rows.is_empty()
    };
    if empty {
        object.remove("party");
    }
    None
}

fn inventory_list(member: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    drop_if_null(member, "inventory");
    let empty = {
        let inventory = member.get_mut("inventory")?;
        let Some(rows) = inventory.as_array_mut() else {
            return Some(diagnostic(
                &format!("{path}/inventory"),
                "INVALID_PARTY",
                "inventory must be a list of the items this file already names. This file was not imported.",
            ));
        };
        for (index, item) in rows.iter_mut().enumerate() {
            let trimmed = match item.as_str() {
                Some(text) => text.trim().to_string(),
                None => {
                    return Some(diagnostic(
                        &format!("{path}/inventory/{index}"),
                        "INVALID_PARTY",
                        "each inventory entry must name an item this file already contains. This file was not imported.",
                    ))
                }
            };
            if trimmed.is_empty() {
                return Some(diagnostic(
                    &format!("{path}/inventory/{index}"),
                    "MISSING_FIELD",
                    "each inventory entry needs the item id this file already gives. This file was not imported.",
                ));
            }
            *item = json!(trimmed);
        }
        rows.is_empty()
    };
    if empty {
        member.remove("inventory");
    }
    None
}

fn party_dice(member: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    drop_if_null(member, "dice");
    let empty = {
        let dice = member.get_mut("dice")?;
        let Some(rows) = dice.as_array_mut() else {
            return Some(diagnostic(
                &format!("{path}/dice"),
                "INVALID_PARTY",
                "dice must be a list of the dice this file already names. This file was not imported.",
            ));
        };
        let mut seen = BTreeSet::new();
        for (index, row) in rows.iter_mut().enumerate() {
            let die_path = format!("{path}/dice/{index}");
            let Some(die) = row.as_object_mut() else {
                return Some(diagnostic(
                    &die_path,
                    "INVALID_PARTY",
                    "each die needs an id and the faces this file already gives. This file was not imported.",
                ));
            };
            if let Some(problem) = unsupported_key(die, DIE_FIELDS, &die_path) {
                return Some(problem);
            }
            trim_string(die, "id");
            drop_if_null(die, "id");
            if let Some(problem) = required_text(
                die,
                "id",
                "each die needs an id. This file was not imported.",
            ) {
                return Some(at_path(&die_path, problem));
            }
            let id = die.get("id").and_then(Value::as_str).unwrap_or("");
            if !seen.insert(id.to_string()) {
                return Some(diagnostic(
                    &format!("{die_path}/id"),
                    "DUPLICATE_DIE",
                    format!(
                        "duplicate die id \"{id}\". Keep the id this member already uses. This file was not imported."
                    ),
                ));
            }
            if let Some(problem) = die_faces(die, &die_path) {
                return Some(problem);
            }
        }
        rows.is_empty()
    };
    if empty {
        member.remove("dice");
    }
    None
}

fn die_faces(die: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    drop_if_null(die, "faces");
    let faces = die.get_mut("faces")?;
    let Some(rows) = faces.as_array_mut() else {
        return Some(diagnostic(
            &format!("{path}/faces"),
            "INVALID_PARTY",
            "faces must be a list of the faces this file already gives. This file was not imported.",
        ));
    };
    for (index, face) in rows.iter_mut().enumerate() {
        let face_path = format!("{path}/faces/{index}");
        if blank_face(face) {
            if let Value::String(text) = face {
                *text = text.trim().to_string();
            }
            continue;
        }
        let Some(points) = face.as_object_mut() else {
            return Some(diagnostic(
                &face_path,
                "INVALID_PARTY",
                "each face must be a mapping of the points this file already gives, or a blank. This file was not imported.",
            ));
        };
        for (attr, value) in points.iter() {
            if path_key(attr) {
                return Some(diagnostic(
                    &format!("{face_path}/{attr}"),
                    "UNSUPPORTED_FIELD",
                    format!(
                        "face key \"{attr}\" is a path. Keep the attribute name this file already uses. This file was not imported."
                    ),
                ));
            }
            if value.as_i64().is_none() {
                return Some(diagnostic(
                    &format!("{face_path}/{attr}"),
                    "INVALID_PARTY",
                    format!(
                        "\"{attr}\" must be a whole number of points this file already gives. This file was not imported."
                    ),
                ));
            }
        }
    }
    None
}

fn blank_face(face: &Value) -> bool {
    match face {
        Value::Null => true,
        Value::Number(number) if number.as_i64() == Some(0) => true,
        Value::String(text) if text.trim().eq_ignore_ascii_case("blank") => true,
        Value::Object(map) if map.is_empty() => true,
        _ => false,
    }
}

fn party_sheet(member: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    let keys: Vec<String> = member.keys().cloned().collect();
    for key in keys {
        if PARTY_FIELDS.contains(&key.as_str()) {
            continue;
        }
        if path_key(&key) {
            return Some(diagnostic(
                &format!("{path}/{key}"),
                "UNSUPPORTED_FIELD",
                format!(
                    "sheet key \"{key}\" is a path. Keep the field this file already wrote. This file was not imported."
                ),
            ));
        }
        drop_if_null(member, &key);
        if !member.contains_key(&key) {
            continue;
        }
        if PARTY_MAPS.contains(&key.as_str()) {
            let Some(map) = member.get(&key).and_then(Value::as_object) else {
                return Some(diagnostic(
                    &format!("{path}/{key}"),
                    "INVALID_PARTY",
                    format!(
                        "\"{key}\" must be the mapping this file already wrote. This file was not imported."
                    ),
                ));
            };
            if let Some(problem) = sheet_map_keys(map, &format!("{path}/{key}")) {
                return Some(problem);
            }
        } else if PARTY_LISTS.contains(&key.as_str())
            && member.get(&key).and_then(Value::as_array).is_none()
        {
            return Some(diagnostic(
                &format!("{path}/{key}"),
                "INVALID_PARTY",
                format!(
                    "\"{key}\" must be the list this file already wrote. This file was not imported."
                ),
            ));
        } else if let Some(value) = member.get(&key) {
            if let Some(problem) = authored_value(value, &format!("{path}/{key}")) {
                return Some(problem);
            }
        }
    }
    None
}

fn sheet_map_keys(map: &Map<String, Value>, path: &str) -> Option<Diagnostic> {
    for (key, value) in map {
        if path_key(key) {
            return Some(diagnostic(
                &format!("{path}/{key}"),
                "UNSUPPORTED_FIELD",
                format!(
                    "sheet key \"{key}\" is a path. Keep the name this file already wrote. This file was not imported."
                ),
            ));
        }
        if let Some(problem) = authored_value(value, &format!("{path}/{key}")) {
            return Some(problem);
        }
    }
    None
}

fn authored_value(value: &Value, path: &str) -> Option<Diagnostic> {
    match value {
        Value::Object(map) => sheet_map_keys(map, path),
        Value::Array(rows) => {
            for (index, row) in rows.iter().enumerate() {
                if let Some(problem) = authored_value(row, &format!("{path}/{index}")) {
                    return Some(problem);
                }
            }
            None
        }
        _ => None,
    }
}

fn path_key(key: &str) -> bool {
    key.is_empty() || key == "." || key.contains('/') || key.contains('\\') || key.contains("..")
}

fn reaction_list(object: &mut Map<String, Value>) -> Option<Diagnostic> {
    drop_if_null(object, "reactions");
    let empty = {
        let reactions = object.get_mut("reactions")?;
        let Some(rows) = reactions.as_array_mut() else {
            return Some(diagnostic(
                "/reactions",
                "INVALID_REACTION",
                "reactions must be a list of the reactions this file already names. This file was not imported.",
            ));
        };
        let mut seen = BTreeSet::new();
        for (index, row) in rows.iter_mut().enumerate() {
            let path = format!("/reactions/{index}");
            let Some(reaction) = row.as_object_mut() else {
                return Some(diagnostic(
                    &path,
                    "INVALID_REACTION",
                    "each reaction needs an id. This file was not imported.",
                ));
            };
            for key in ["id", "name"] {
                trim_string(reaction, key);
                drop_if_null(reaction, key);
            }
            if let Some(problem) = required_text(
                reaction,
                "id",
                "each reaction needs an id. This file was not imported.",
            ) {
                return Some(at_path(&path, problem));
            }
            if let Some(problem) = optional_text(reaction, "name", &path) {
                return Some(problem);
            }
            drop_if_blank(reaction, "name");
            drop_if_null(reaction, "cost");
            if let Some(cost) = reaction.get("cost") {
                let Some(map) = cost.as_object() else {
                    return Some(diagnostic(
                        &format!("{path}/cost"),
                        "INVALID_REACTION",
                        "cost must be the mapping this file already wrote. This file was not imported.",
                    ));
                };
                if let Some(problem) = sheet_map_keys(map, &format!("{path}/cost")) {
                    return Some(problem);
                }
            }
            drop_if_null(reaction, "defence");
            if let Some(problem) = optional_whole(reaction, "defence", &path, "INVALID_REACTION") {
                return Some(problem);
            }
            let id = reaction.get("id").and_then(Value::as_str).unwrap_or("");
            if !seen.insert(id.to_string()) {
                return Some(diagnostic(
                    &format!("{path}/id"),
                    "DUPLICATE_REACTION",
                    format!(
                        "duplicate reaction id \"{id}\". Keep the id this document already uses. This file was not imported."
                    ),
                ));
            }
            if let Some(problem) = kept_fields(reaction, REACTION_FIELDS, &path) {
                return Some(problem);
            }
        }
        rows.is_empty()
    };
    if empty {
        object.remove("reactions");
    }
    None
}

fn enemy_attacks(enemy: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    drop_if_null(enemy, "attacks");
    drop_if_null(enemy, "attack_choice");
    let mut attack_ids = BTreeSet::new();
    if enemy.contains_key("attacks") {
        let empty = {
            let attacks = enemy.get_mut("attacks")?;
            let Some(rows) = attacks.as_array_mut() else {
                return Some(diagnostic(
                    &format!("{path}/attacks"),
                    "INVALID_ENCOUNTER",
                    "attacks must be a list of the attacks this file already names. This file was not imported.",
                ));
            };
            for (index, row) in rows.iter_mut().enumerate() {
                let attack_path = format!("{path}/attacks/{index}");
                let Some(attack) = row.as_object_mut() else {
                    return Some(diagnostic(
                        &attack_path,
                        "INVALID_ENCOUNTER",
                        "each attack needs an id. This file was not imported.",
                    ));
                };
                for key in ["id", "name", "damage"] {
                    trim_string(attack, key);
                    drop_if_null(attack, key);
                }
                if let Some(problem) = required_text(
                    attack,
                    "id",
                    "each attack needs an id. This file was not imported.",
                ) {
                    return Some(at_path(&attack_path, problem));
                }
                for key in ["name", "damage"] {
                    if let Some(problem) = optional_text(attack, key, &attack_path) {
                        return Some(problem);
                    }
                    drop_if_blank(attack, key);
                }
                let id = attack.get("id").and_then(Value::as_str).unwrap_or("");
                if !attack_ids.insert(id.to_string()) {
                    return Some(diagnostic(
                        &format!("{attack_path}/id"),
                        "DUPLICATE_ATTACK",
                        format!(
                            "duplicate attack id \"{id}\". Keep the id this enemy already uses. This file was not imported."
                        ),
                    ));
                }
                if let Some(problem) = kept_fields(attack, ATTACK_FIELDS, &attack_path) {
                    return Some(problem);
                }
            }
            rows.is_empty()
        };
        if empty {
            enemy.remove("attacks");
        }
    }
    if !enemy.contains_key("attack_choice") {
        return None;
    }
    if attack_ids.is_empty() {
        return Some(diagnostic(
            &format!("{path}/attack_choice"),
            "MISSING_FIELD",
            "attack_choice needs the attacks this file already names. This file was not imported.",
        ));
    }
    let Some(choice) = enemy
        .get_mut("attack_choice")
        .and_then(Value::as_object_mut)
    else {
        return Some(diagnostic(
            &format!("{path}/attack_choice"),
            "INVALID_ENCOUNTER",
            "attack_choice must be the mapping this file already wrote. This file was not imported.",
        ));
    };
    let choice_path = format!("{path}/attack_choice");
    drop_if_null(choice, "die");
    drop_if_null(choice, "table");
    if let Some(problem) = attack_choice_table(choice, &choice_path, &attack_ids) {
        return Some(problem);
    }
    kept_fields(choice, ATTACK_CHOICE_FIELDS, &choice_path)
}

fn attack_choice_table(
    choice: &mut Map<String, Value>,
    path: &str,
    attack_ids: &BTreeSet<String>,
) -> Option<Diagnostic> {
    let table = choice.get_mut("table")?;
    let Some(rows) = table.as_array_mut() else {
        return Some(diagnostic(
            &format!("{path}/table"),
            "INVALID_ENCOUNTER",
            "attack_choice table must be a list of the rows this file already gives. This file was not imported.",
        ));
    };
    for (index, row) in rows.iter_mut().enumerate() {
        let row_path = format!("{path}/table/{index}");
        let Some(entry) = row.as_object_mut() else {
            return Some(diagnostic(
                &row_path,
                "INVALID_ENCOUNTER",
                "each attack_choice row needs the range and attack this file already gives. This file was not imported.",
            ));
        };
        trim_string(entry, "attack");
        drop_if_null(entry, "attack");
        drop_if_null(entry, "range");
        if let Some(problem) = required_text(
            entry,
            "attack",
            "each attack_choice row needs the attack this file already names. This file was not imported.",
        ) {
            return Some(at_path(&row_path, problem));
        }
        let attack = entry.get("attack").and_then(Value::as_str).unwrap_or("");
        if !attack_ids.contains(attack) {
            return Some(diagnostic(
                &format!("{row_path}/attack"),
                "UNKNOWN_REFERENCE",
                format!(
                    "attack \"{attack}\" is not an attack this enemy already names. Point it at one this file already wrote. This file was not imported."
                ),
            ));
        }
        if let Some(problem) = kept_fields(entry, ATTACK_ROW_FIELDS, &row_path) {
            return Some(problem);
        }
    }
    None
}

fn kept_fields(object: &Map<String, Value>, known: &[&str], path: &str) -> Option<Diagnostic> {
    for (key, value) in object {
        if known.contains(&key.as_str()) {
            continue;
        }
        if path_key(key) {
            return Some(diagnostic(
                &format!("{path}/{key}"),
                "UNSUPPORTED_FIELD",
                format!(
                    "field \"{key}\" is a path. Keep the field this file already wrote. This file was not imported."
                ),
            ));
        }
        if let Some(problem) = authored_value(value, &format!("{path}/{key}")) {
            return Some(problem);
        }
    }
    None
}

fn journal_unlock(entry: &mut Map<String, Value>, path: &str) -> Option<Diagnostic> {
    drop_if_null(entry, "unlock");
    let unlock = entry.get_mut("unlock")?;
    let Some(object) = unlock.as_object_mut() else {
        return Some(diagnostic(
            &format!("{path}/unlock"),
            "INVALID_JOURNAL",
            "an unlock must name the trigger this file already gives. This file was not imported.",
        ));
    };
    let unlock_path = format!("{path}/unlock");
    if let Some(problem) = unsupported_key(object, UNLOCK_FIELDS, &unlock_path) {
        return Some(problem);
    }
    for key in ["on", "location", "item", "npc", "feature", "fact", "enemy"] {
        trim_string(object, key);
        drop_if_null(object, key);
    }
    if let Some(problem) = required_text(
        object,
        "on",
        "an unlock needs the trigger this file already gives. This file was not imported.",
    ) {
        return Some(at_path(&unlock_path, problem));
    }
    let trigger = object.get("on").and_then(Value::as_str).unwrap_or("");
    if !JOURNAL_TRIGGERS.contains(&trigger) {
        return Some(diagnostic(
            &format!("{unlock_path}/on"),
            "UNSUPPORTED_TRIGGER",
            format!(
                "unsupported trigger \"{trigger}\". Use a trigger this file already names. This file was not imported."
            ),
        ));
    }
    for key in ["location", "item", "npc", "feature", "fact", "enemy"] {
        if let Some(problem) = optional_text(object, key, &unlock_path) {
            return Some(problem);
        }
        drop_if_blank(object, key);
    }
    drop_if_null(object, "stage");
    optional_whole(object, "stage", &unlock_path, "INVALID_JOURNAL")
}

fn journal_links(document: &SavedScenario) -> Vec<Diagnostic> {
    let mut problems = Vec::new();
    let places: BTreeSet<&str> = document
        .locations
        .iter()
        .map(|place| place.id.as_str())
        .collect();
    let items: BTreeSet<&str> = document.items.iter().map(|item| item.id.as_str()).collect();
    let mut people: BTreeSet<&str> = document
        .npcs
        .iter()
        .map(|person| person.id.as_str())
        .collect();
    for member in &document.party {
        people.insert(member.id.as_str());
    }
    let facts: BTreeSet<&str> = document.facts.iter().map(|fact| fact.id.as_str()).collect();
    let features: BTreeSet<&str> = document
        .locations
        .iter()
        .flat_map(|place| place.features.iter().map(|feature| feature.id.as_str()))
        .collect();
    let mut foes = BTreeSet::new();
    for encounter in &document.encounters {
        foes.insert(encounter.id.as_str());
        foes.insert(encounter.name.as_str());
        for enemy in &encounter.enemies {
            if !enemy.id.is_empty() {
                foes.insert(enemy.id.as_str());
            }
            foes.insert(enemy.name.as_str());
        }
    }
    let kept: BTreeSet<&str> = document
        .journal
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    for (index, entry) in document.journal.iter().enumerate() {
        if !entry.expands.is_empty() && !kept.contains(entry.expands.as_str()) {
            problems.push(diagnostic(
                &format!("/journal/{index}/expands"),
                "UNKNOWN_REFERENCE",
                format!(
                    "expands \"{}\" is not a journal entry in this file. Point it at one this document already names. This file was not imported.",
                    entry.expands
                ),
            ));
        }
        let Some(unlock) = &entry.unlock else {
            continue;
        };
        let required = match unlock.on.as_str() {
            "enter" => Some("location"),
            "read" => Some("item"),
            "talk" => Some("npc"),
            "examine" | "recall" => Some("feature"),
            "learn" => Some("fact"),
            "see_enemy" | "defeat" => Some("enemy"),
            _ => None,
        };
        if let Some(key) = required {
            let value = unlock_ref(unlock, key);
            if value.is_empty() {
                problems.push(diagnostic(
                    &format!("/journal/{index}/unlock/{key}"),
                    "MISSING_FIELD",
                    format!(
                        "trigger \"{}\" needs a {key} this file already names. This file was not imported.",
                        unlock.on
                    ),
                ));
                continue;
            }
        }
        for (key, value) in unlock_refs(unlock) {
            if value.is_empty() {
                continue;
            }
            let known = match key {
                "location" => places.contains(value),
                "item" => items.contains(value),
                "npc" => people.contains(value),
                "feature" => features.contains(value),
                "fact" => facts.contains(value),
                "enemy" => foes.contains(value),
                _ => false,
            };
            if !known {
                problems.push(diagnostic(
                    &format!("/journal/{index}/unlock/{key}"),
                    "UNKNOWN_REFERENCE",
                    format!(
                        "{key} \"{value}\" is not in this file. Point it at one this document already names. This file was not imported."
                    ),
                ));
            }
        }
    }
    problems
}

fn unlock_ref<'a>(unlock: &'a JournalUnlock, key: &str) -> &'a str {
    match key {
        "location" => unlock.location.as_str(),
        "item" => unlock.item.as_str(),
        "npc" => unlock.npc.as_str(),
        "feature" => unlock.feature.as_str(),
        "fact" => unlock.fact.as_str(),
        "enemy" => unlock.enemy.as_str(),
        _ => "",
    }
}

fn unlock_refs(unlock: &JournalUnlock) -> [(&str, &str); 6] {
    [
        ("location", unlock.location.as_str()),
        ("item", unlock.item.as_str()),
        ("npc", unlock.npc.as_str()),
        ("feature", unlock.feature.as_str()),
        ("fact", unlock.fact.as_str()),
        ("enemy", unlock.enemy.as_str()),
    ]
}

fn scenario_links(document: &SavedScenario) -> Vec<Diagnostic> {
    let mut problems = Vec::new();
    let ids: BTreeSet<&str> = document
        .locations
        .iter()
        .map(|place| place.id.as_str())
        .collect();
    if !ids.contains(document.starting_location.as_str()) {
        problems.push(diagnostic(
            "/starting_location",
            "UNKNOWN_REFERENCE",
            format!(
                "starting_location \"{}\" is not a place in this file. Point it at one this document already names. This file was not imported.",
                document.starting_location
            ),
        ));
    }
    if !document.ending_location.is_empty() && !ids.contains(document.ending_location.as_str()) {
        problems.push(diagnostic(
            "/ending_location",
            "UNKNOWN_REFERENCE",
            format!(
                "ending_location \"{}\" is not a place in this file. Point it at one this document already names. This file was not imported.",
                document.ending_location
            ),
        ));
    }
    for (index, place) in document.locations.iter().enumerate() {
        for (exit_index, exit) in place.exits.iter().enumerate() {
            if !ids.contains(exit.as_str()) {
                problems.push(diagnostic(
                    &format!("/locations/{index}/exits/{exit_index}"),
                    "UNKNOWN_REFERENCE",
                    format!(
                        "exit \"{exit}\" is not a place in this file. Point it at one this document already names. This file was not imported."
                    ),
                ));
            }
        }
    }
    for (index, person) in document.npcs.iter().enumerate() {
        if !person.location.is_empty() && !ids.contains(person.location.as_str()) {
            problems.push(diagnostic(
                &format!("/npcs/{index}/location"),
                "UNKNOWN_REFERENCE",
                format!(
                    "location \"{}\" is not a place in this file. Point it at one this document already names. This file was not imported.",
                    person.location
                ),
            ));
        }
    }
    let mut people: BTreeSet<&str> = document
        .npcs
        .iter()
        .map(|person| person.id.as_str())
        .collect();
    for member in &document.party {
        people.insert(member.id.as_str());
    }
    let fact_ids: BTreeSet<&str> = document.facts.iter().map(|fact| fact.id.as_str()).collect();
    for (index, fact) in document.facts.iter().enumerate() {
        for (who, name) in fact.known_by.iter().enumerate() {
            if !people.contains(name.as_str()) {
                problems.push(diagnostic(
                    &format!("/facts/{index}/known_by/{who}"),
                    "UNKNOWN_REFERENCE",
                    format!(
                        "known_by \"{name}\" is not a person in this file. Point it at one this document already names. This file was not imported."
                    ),
                ));
            }
        }
    }
    for (index, item) in document.items.iter().enumerate() {
        if !item.at.is_empty() && !ids.contains(item.at.as_str()) {
            problems.push(diagnostic(
                &format!("/items/{index}/at"),
                "UNKNOWN_REFERENCE",
                format!(
                    "at \"{}\" is not a place in this file. Point it at one this document already names. This file was not imported.",
                    item.at
                ),
            ));
        }
    }
    for (index, encounter) in document.encounters.iter().enumerate() {
        if !encounter.location.is_empty() && !ids.contains(encounter.location.as_str()) {
            problems.push(diagnostic(
                &format!("/encounters/{index}/location"),
                "UNKNOWN_REFERENCE",
                format!(
                    "location \"{}\" is not a place in this file. Point it at one this document already names. This file was not imported.",
                    encounter.location
                ),
            ));
        }
    }
    for (index, aim) in document.objectives.iter().enumerate() {
        if !aim.requires_fact.is_empty() && !fact_ids.contains(aim.requires_fact.as_str()) {
            problems.push(diagnostic(
                &format!("/objectives/{index}/requires_fact"),
                "UNKNOWN_REFERENCE",
                format!(
                    "requires_fact \"{}\" is not a fact in this file. Point it at one this document already names. This file was not imported.",
                    aim.requires_fact
                ),
            ));
        }
    }
    problems.extend(journal_links(document));
    let item_ids: BTreeSet<&str> = document.items.iter().map(|item| item.id.as_str()).collect();
    for (index, member) in document.party.iter().enumerate() {
        for (slot, item) in member.inventory.iter().enumerate() {
            if !item_ids.contains(item.as_str()) {
                problems.push(diagnostic(
                    &format!("/party/{index}/inventory/{slot}"),
                    "UNKNOWN_REFERENCE",
                    format!(
                        "inventory \"{item}\" is not an item in this file. Point it at one this document already names. This file was not imported."
                    ),
                ));
            }
        }
    }
    if !problems.is_empty() {
        return problems;
    }
    let reached = reachable_places(document);
    let start_name = document
        .locations
        .iter()
        .find(|place| place.id == document.starting_location)
        .map(|place| place.name.as_str())
        .unwrap_or(document.starting_location.as_str());
    for (index, place) in document.locations.iter().enumerate() {
        if !reached.contains(place.id.as_str()) {
            problems.push(diagnostic(
                &format!("/locations/{index}"),
                "UNREACHABLE_PLACE",
                format!(
                    "place \"{}\" cannot be reached from \"{start_name}\". Connect it from a place this file already names. This file was not imported.",
                    place.name
                ),
            ));
        }
    }
    problems
}

fn reachable_places(document: &SavedScenario) -> BTreeSet<String> {
    let mut reached = BTreeSet::new();
    let mut pending = vec![document.starting_location.clone()];
    reached.insert(document.starting_location.clone());
    while let Some(current) = pending.pop() {
        let Some(place) = document.locations.iter().find(|place| place.id == current) else {
            continue;
        };
        let exits = place.exits.clone();
        for exit in exits {
            if document
                .locations
                .iter()
                .any(|candidate| candidate.id == exit)
                && reached.insert(exit.clone())
            {
                pending.push(exit);
            }
        }
    }
    reached
}

fn unsupported_key(
    object: &Map<String, Value>,
    allowed: &[&str],
    path: &str,
) -> Option<Diagnostic> {
    let key = object.keys().find(|key| !allowed.contains(&key.as_str()))?;
    Some(diagnostic(
        &format!("{path}/{key}"),
        "UNSUPPORTED_FIELD",
        format!("unsupported field \"{key}\". This file was not imported."),
    ))
}

fn required_text(object: &Map<String, Value>, key: &str, message: &str) -> Option<Diagnostic> {
    match object.get(key) {
        Some(Value::String(text)) if !text.is_empty() => None,
        Some(Value::String(_)) | None => {
            Some(diagnostic(&format!("/{key}"), "MISSING_FIELD", message))
        }
        _ => Some(diagnostic(
            &format!("/{key}"),
            "INVALID_DOCUMENT",
            format!("\"{key}\" must be text. This file was not imported."),
        )),
    }
}

fn optional_text(object: &Map<String, Value>, key: &str, path: &str) -> Option<Diagnostic> {
    match object.get(key) {
        None | Some(Value::String(_)) => None,
        _ => Some(diagnostic(
            &format!("{path}/{key}"),
            "INVALID_DOCUMENT",
            format!("\"{key}\" must be text. This file was not imported."),
        )),
    }
}

fn at_path(path: &str, problem: Diagnostic) -> Diagnostic {
    let key = problem.path.trim_start_matches('/');
    diagnostic(&format!("{path}/{key}"), problem.code, problem.message)
}

fn optional_bool(object: &Map<String, Value>, key: &str) -> Option<Diagnostic> {
    match object.get(key) {
        None | Some(Value::Bool(_)) => None,
        _ => Some(diagnostic(
            &format!("/{key}"),
            "INVALID_DOCUMENT",
            format!("\"{key}\" must be true or false. This file was not imported."),
        )),
    }
}

fn trim_string(object: &mut Map<String, Value>, key: &str) {
    if let Some(Value::String(text)) = object.get_mut(key) {
        *text = text.trim().to_string();
    }
}

fn drop_if_null(object: &mut Map<String, Value>, key: &str) {
    if object.get(key).is_some_and(Value::is_null) {
        object.remove(key);
    }
}

fn drop_if_blank(object: &mut Map<String, Value>, key: &str) {
    if object
        .get(key)
        .and_then(Value::as_str)
        .is_some_and(str::is_empty)
    {
        object.remove(key);
    }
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

    fn corridor() -> Value {
        json!({
            "id": "bell",
            "title": "Bell",
            "ruleset": "hearth-kit",
            "designer": "Mira Holt",
            "author": "Mira Holt",
            "developer": "Enedi",
            "built_in": true,
            "description": "The hearths are cold.",
            "setup": "Dusk over the square.",
            "starting_location": "square",
            "ending_location": "bridge",
            "locations": [
                {
                    "id": "square",
                    "name": "The Square",
                    "description": "Cold hearthstones.",
                    "exits": ["bridge"]
                },
                {
                    "id": "bridge",
                    "name": "The Bridge",
                    "description": "A low stone bridge.",
                    "exits": ["square"]
                }
            ]
        })
    }

    #[test]
    fn scenario_places_round_trip_credits_and_the_named_start() {
        let source = corridor();
        let imported = parsed(&import_scenario(&serde_yaml::to_string(&source).unwrap()));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = &imported["document"];
        assert_eq!(document["id"], "bell");
        assert_eq!(document["title"], "Bell");
        assert_eq!(document["ruleset"], "hearth-kit");
        assert_eq!(document["designer"], "Mira Holt");
        assert_eq!(document["author"], "Mira Holt");
        assert_eq!(document["developer"], "Enedi");
        assert!(document.get("publisher").is_none());
        assert_eq!(document["built_in"], json!(true));
        assert_eq!(document["description"], "The hearths are cold.");
        assert_eq!(document["starting_location"], "square");
        assert_eq!(document["ending_location"], "bridge");
        assert_eq!(document["locations"][0]["id"], "square");
        assert_eq!(document["locations"][0]["name"], "The Square");
        assert_eq!(document["locations"][0]["exits"], json!(["bridge"]));
        assert_eq!(document["locations"][1]["id"], "bridge");
        assert!(document.get("party").is_none());
        assert_eq!(document["locations"].as_array().unwrap().len(), 2);

        let as_json = parsed(&export_scenario(&document.to_string(), "json"));
        let as_yaml = parsed(&export_scenario(&document.to_string(), "yaml"));
        assert_eq!(
            parsed(&import_scenario(as_json["body"].as_str().unwrap()))["document"],
            *document
        );
        assert_eq!(
            parsed(&import_scenario(as_yaml["body"].as_str().unwrap()))["document"],
            *document
        );

        let compiled = parsed(&crate::compile_json(&document.to_string()).unwrap());
        assert_eq!(compiled["plan"], Value::Null);
        assert_eq!(compiled["diagnostics"][0]["code"], "UNKNOWN_FORMAT");
        assert!(compiled["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("missing format"));
    }

    #[test]
    fn a_missing_start_or_unreachable_place_is_not_imported() {
        let mut missing_title = corridor();
        missing_title.as_object_mut().unwrap().remove("title");
        let refused_title = parsed(&import_scenario(&missing_title.to_string()));
        assert_eq!(refused_title["ok"], json!(false));
        assert!(refused_title.get("document").is_none());
        assert_eq!(refused_title["diagnostics"][0]["path"], "/title");
        assert_eq!(refused_title["diagnostics"][0]["code"], "MISSING_FIELD");
        let title_message = refused_title["diagnostics"][0]["message"].as_str().unwrap();
        assert!(title_message.contains("not imported"), "{title_message}");
        assert!(!title_message.contains("Untitled"), "{title_message}");

        let mut missing_ruleset = corridor();
        missing_ruleset.as_object_mut().unwrap().remove("ruleset");
        let refused_ruleset = parsed(&import_scenario(&missing_ruleset.to_string()));
        assert_eq!(refused_ruleset["ok"], json!(false));
        assert!(refused_ruleset.get("document").is_none());
        assert!(!refused_ruleset["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("hearth-kit"));

        let mut missing_start = corridor();
        missing_start
            .as_object_mut()
            .unwrap()
            .remove("starting_location");
        let refused_start = parsed(&import_scenario(&missing_start.to_string()));
        assert_eq!(
            refused_start["diagnostics"][0]["path"],
            "/starting_location"
        );
        assert_eq!(refused_start["diagnostics"][0]["code"], "MISSING_FIELD");
        assert!(refused_start.get("document").is_none());

        let mut unknown_start = corridor();
        unknown_start["starting_location"] = json!("hollow");
        let refused_unknown = parsed(&import_scenario(&unknown_start.to_string()));
        assert_eq!(
            refused_unknown["diagnostics"][0]["code"],
            "UNKNOWN_REFERENCE"
        );
        assert_eq!(
            refused_unknown["diagnostics"][0]["path"],
            "/starting_location"
        );
        assert!(refused_unknown.get("document").is_none());

        let mut unknown_exit = corridor();
        unknown_exit["locations"][0]["exits"] = json!(["hollow"]);
        let refused_exit = parsed(&import_scenario(&unknown_exit.to_string()));
        assert_eq!(refused_exit["diagnostics"][0]["code"], "UNKNOWN_REFERENCE");
        assert_eq!(
            refused_exit["diagnostics"][0]["path"],
            "/locations/0/exits/0"
        );
        assert!(refused_exit.get("document").is_none());

        let mut unreachable = corridor();
        unreachable["locations"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "hollow", "name": "The Hollow"}));
        let refused_far = parsed(&import_scenario(&unreachable.to_string()));
        assert_eq!(refused_far["ok"], json!(false));
        assert!(refused_far.get("document").is_none());
        assert_eq!(refused_far["diagnostics"][0]["code"], "UNREACHABLE_PLACE");
        assert_eq!(refused_far["diagnostics"][0]["path"], "/locations/2");
        let far_message = refused_far["diagnostics"][0]["message"].as_str().unwrap();
        assert!(far_message.contains("The Hollow"), "{far_message}");
        assert!(far_message.contains("The Square"), "{far_message}");
        assert!(far_message.contains("not imported"), "{far_message}");

        let mut duplicate = corridor();
        duplicate["locations"][1]["id"] = json!("square");
        let refused_duplicate = parsed(&import_scenario(&duplicate.to_string()));
        assert_eq!(
            refused_duplicate["diagnostics"][0]["code"],
            "DUPLICATE_PLACE"
        );
        assert_eq!(
            refused_duplicate["diagnostics"][0]["path"],
            "/locations/1/id"
        );
        assert!(refused_duplicate.get("document").is_none());

        let mut extra = corridor();
        extra["narration"] = json!("The mist speaks.");
        let kept_extra = parsed(&import_scenario(&extra.to_string()));
        assert_eq!(kept_extra["ok"], true, "{kept_extra}");
        assert_eq!(kept_extra["document"]["narration"], "The mist speaks.");

        let mut path_key = corridor();
        path_key["../secret"] = json!("leave");
        let refused_path = parsed(&import_scenario(&path_key.to_string()));
        assert_eq!(refused_path["diagnostics"][0]["code"], "UNSUPPORTED_FIELD");
        assert_eq!(refused_path["diagnostics"][0]["path"], "/../secret");
        assert!(refused_path.get("document").is_none());
    }

    fn with_features(mut source: Value) -> Value {
        source["locations"][0]["features"] = json!([{
            "id": "hearth",
            "name": "The Cold Hearth",
            "text": "The stones are cold to the touch.",
            "words": ["hearth", "stones"]
        }]);
        source["locations"][1]["features"] = json!([{
            "id": "span",
            "name": "The Span",
            "description": "A low stone bridge."
        }]);
        source
    }

    #[test]
    fn place_features_round_trip_the_words_the_file_wrote() {
        let imported = parsed(&import_scenario(&with_features(corridor()).to_string()));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = &imported["document"];
        let hearth = &document["locations"][0]["features"][0];
        assert_eq!(hearth["id"], "hearth");
        assert_eq!(hearth["name"], "The Cold Hearth");
        assert_eq!(hearth["text"], "The stones are cold to the touch.");
        assert_eq!(hearth["words"], json!(["hearth", "stones"]));
        assert!(hearth.get("description").is_none());
        let span = &document["locations"][1]["features"][0];
        assert_eq!(span["id"], "span");
        assert_eq!(span["description"], "A low stone bridge.");
        assert!(span.get("text").is_none());
        assert!(span.get("words").is_none());
        assert_eq!(document["starting_location"], "square");
        assert_eq!(document["designer"], "Mira Holt");
        assert!(document.get("party").is_none());

        let exported = parsed(&export_scenario(&document.to_string(), "yaml"));
        assert_eq!(
            parsed(&import_scenario(exported["body"].as_str().unwrap()))["document"],
            *document
        );
        let compiled = parsed(&crate::compile_json(&document.to_string()).unwrap());
        assert_eq!(compiled["plan"], Value::Null);
        assert!(compiled["plan"].get("features").is_none());
    }

    #[test]
    fn a_feature_without_a_name_or_a_duplicate_id_is_not_imported() {
        let mut missing_name = with_features(corridor());
        missing_name["locations"][0]["features"][0]
            .as_object_mut()
            .unwrap()
            .remove("name");
        let refused_name = parsed(&import_scenario(&missing_name.to_string()));
        assert_eq!(refused_name["ok"], json!(false));
        assert!(refused_name.get("document").is_none());
        assert_eq!(
            refused_name["diagnostics"][0]["path"],
            "/locations/0/features/0/name"
        );
        assert_eq!(refused_name["diagnostics"][0]["code"], "MISSING_FIELD");
        assert!(refused_name["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("not imported"));

        let mut duplicate = with_features(corridor());
        duplicate["locations"][0]["features"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "hearth", "name": "Another Hearth"}));
        let refused_duplicate = parsed(&import_scenario(&duplicate.to_string()));
        assert_eq!(refused_duplicate["ok"], json!(false));
        assert!(refused_duplicate.get("document").is_none());
        assert_eq!(
            refused_duplicate["diagnostics"][0]["code"],
            "DUPLICATE_FEATURE"
        );
        assert_eq!(
            refused_duplicate["diagnostics"][0]["path"],
            "/locations/0/features/1/id"
        );

        let mut aside = with_features(corridor());
        aside["locations"][0]["features"][0]["aside"] = json!("The mist speaks.");
        let kept_aside = parsed(&import_scenario(&aside.to_string()));
        assert_eq!(kept_aside["ok"], true, "{kept_aside}");
        assert_eq!(
            kept_aside["document"]["locations"][0]["features"][0]["aside"],
            "The mist speaks."
        );
    }

    fn with_maren(mut source: Value) -> Value {
        source["npcs"] = json!([{
            "id": "maren",
            "name": "Old Maren",
            "template_id": "maren",
            "personality": "wary, grieving, keeps the old rites",
            "motivations": "wants the fires rekindled",
            "knowledge": ["the hearth-fires are the heart of the village"],
            "relationships": ["keeps the hearth-rites"],
            "location": "square",
            "portrait": "maren.jpg"
        }]);
        source
    }

    #[test]
    fn scenario_people_round_trip_without_filling_a_kit_row() {
        let imported = parsed(&import_scenario(&with_maren(corridor()).to_string()));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = &imported["document"];
        assert_eq!(document["npcs"].as_array().unwrap().len(), 1);
        let maren = &document["npcs"][0];
        assert_eq!(maren["id"], "maren");
        assert_eq!(maren["name"], "Old Maren");
        assert_eq!(maren["template_id"], "maren");
        assert_eq!(maren["personality"], "wary, grieving, keeps the old rites");
        assert_eq!(
            maren["knowledge"],
            json!(["the hearth-fires are the heart of the village"])
        );
        assert_eq!(maren["relationships"], json!(["keeps the hearth-rites"]));
        assert_eq!(maren["location"], "square");
        assert_eq!(maren["portrait"], "maren.jpg");
        assert!(maren.get("hp").is_none());

        let mut spoken = with_maren(corridor());
        spoken["npcs"][0]["knowledge"] = json!("Saw someone too pale near the door.");
        let kept_line = parsed(&import_scenario(&spoken.to_string()));
        assert_eq!(kept_line["ok"], true, "{kept_line}");
        assert_eq!(
            kept_line["document"]["npcs"][0]["knowledge"],
            "Saw someone too pale near the door."
        );
        assert_eq!(document["locations"].as_array().unwrap().len(), 2);
        assert_eq!(document["designer"], "Mira Holt");
        assert!(document.get("party").is_none());

        let bare = corridor();
        let mut only_template = bare.clone();
        only_template["npcs"] =
            json!([{"id": "maren", "name": "Old Maren", "template_id": "maren"}]);
        let kept = parsed(&import_scenario(&only_template.to_string()));
        assert_eq!(kept["ok"], true, "{kept}");
        let person = &kept["document"]["npcs"][0];
        assert_eq!(person["template_id"], "maren");
        assert!(person.get("personality").is_none());
        assert!(person.get("motivations").is_none());
        assert_eq!(kept["document"]["npcs"].as_array().unwrap().len(), 1);

        let exported = parsed(&export_scenario(&document.to_string(), "json"));
        assert_eq!(
            parsed(&import_scenario(exported["body"].as_str().unwrap()))["document"],
            *document
        );
        let compiled = parsed(&crate::compile_json(&document.to_string()).unwrap());
        assert_eq!(compiled["plan"], Value::Null);
    }

    #[test]
    fn a_person_without_a_name_or_an_unknown_place_is_not_imported() {
        let mut missing_name = with_maren(corridor());
        missing_name["npcs"][0]
            .as_object_mut()
            .unwrap()
            .remove("name");
        let refused_name = parsed(&import_scenario(&missing_name.to_string()));
        assert_eq!(refused_name["ok"], json!(false));
        assert!(refused_name.get("document").is_none());
        assert_eq!(refused_name["diagnostics"][0]["path"], "/npcs/0/name");
        assert_eq!(refused_name["diagnostics"][0]["code"], "MISSING_FIELD");

        let mut unknown_place = with_maren(corridor());
        unknown_place["npcs"][0]["location"] = json!("hollow");
        let refused_place = parsed(&import_scenario(&unknown_place.to_string()));
        assert_eq!(refused_place["ok"], json!(false));
        assert!(refused_place.get("document").is_none());
        assert_eq!(refused_place["diagnostics"][0]["code"], "UNKNOWN_REFERENCE");
        assert_eq!(refused_place["diagnostics"][0]["path"], "/npcs/0/location");

        let mut portrait = with_maren(corridor());
        portrait["npcs"][0]["portrait"] = json!("../maren.jpg");
        let refused_portrait = parsed(&import_scenario(&portrait.to_string()));
        assert_eq!(refused_portrait["ok"], json!(false));
        assert!(refused_portrait.get("document").is_none());
        assert_eq!(refused_portrait["diagnostics"][0]["code"], "UNSAFE_ASSET");
        assert_eq!(
            refused_portrait["diagnostics"][0]["path"],
            "/npcs/0/portrait"
        );

        let mut duplicate = with_maren(corridor());
        duplicate["npcs"].as_array_mut().unwrap().push(json!({
            "id": "maren",
            "name": "Maren Again"
        }));
        let refused_duplicate = parsed(&import_scenario(&duplicate.to_string()));
        assert_eq!(refused_duplicate["ok"], json!(false));
        assert!(refused_duplicate.get("document").is_none());
        assert_eq!(
            refused_duplicate["diagnostics"][0]["code"],
            "DUPLICATE_PERSON"
        );
        assert_eq!(refused_duplicate["diagnostics"][0]["path"], "/npcs/1/id");
    }

    fn with_cold(mut source: Value) -> Value {
        source["facts"] = json!([
            {
                "id": "cold-began",
                "kind": "world",
                "text": "The cold began three nights ago.",
                "known_by": ["maren"]
            },
            {
                "id": "guardian-true",
                "kind": "gm_secret",
                "text": "The guardian feeds on the cold."
            }
        ]);
        source
    }

    #[test]
    fn scenario_facts_round_trip_the_text_and_who_knows_it() {
        let imported = parsed(&import_scenario(
            &with_cold(with_maren(corridor())).to_string(),
        ));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = &imported["document"];
        assert_eq!(document["facts"].as_array().unwrap().len(), 2);
        let cold = &document["facts"][0];
        assert_eq!(cold["id"], "cold-began");
        assert_eq!(cold["kind"], "world");
        assert_eq!(cold["text"], "The cold began three nights ago.");
        assert_eq!(cold["known_by"], json!(["maren"]));
        let secret = &document["facts"][1];
        assert_eq!(secret["id"], "guardian-true");
        assert_eq!(secret["kind"], "gm_secret");
        assert_eq!(secret["text"], "The guardian feeds on the cold.");
        assert!(secret.get("known_by").is_none());
        assert_eq!(document["npcs"][0]["name"], "Old Maren");
        assert!(document.get("party").is_none());

        let mut unkind = with_maren(corridor());
        unkind["facts"] = json!([{
            "id": "cold-began",
            "text": "The cold began three nights ago."
        }]);
        let kept = parsed(&import_scenario(&unkind.to_string()));
        assert_eq!(kept["ok"], true, "{kept}");
        assert!(kept["document"]["facts"][0].get("kind").is_none());
        assert_eq!(kept["document"]["facts"].as_array().unwrap().len(), 1);

        let exported = parsed(&export_scenario(&document.to_string(), "yaml"));
        assert_eq!(
            parsed(&import_scenario(exported["body"].as_str().unwrap()))["document"],
            *document
        );
        let compiled = parsed(&crate::compile_json(&document.to_string()).unwrap());
        assert_eq!(compiled["plan"], Value::Null);
    }

    #[test]
    fn a_fact_without_its_text_or_an_unknown_person_is_not_imported() {
        let mut missing_text = with_cold(with_maren(corridor()));
        missing_text["facts"][0]
            .as_object_mut()
            .unwrap()
            .remove("text");
        let refused_text = parsed(&import_scenario(&missing_text.to_string()));
        assert_eq!(refused_text["ok"], json!(false));
        assert!(refused_text.get("document").is_none());
        assert_eq!(refused_text["diagnostics"][0]["path"], "/facts/0/text");
        assert_eq!(refused_text["diagnostics"][0]["code"], "MISSING_FIELD");
        assert!(refused_text["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("not imported"));

        let mut unknown_person = with_cold(with_maren(corridor()));
        unknown_person["facts"][0]["known_by"] = json!(["wren"]);
        let refused_person = parsed(&import_scenario(&unknown_person.to_string()));
        assert_eq!(refused_person["ok"], json!(false));
        assert!(refused_person.get("document").is_none());
        assert_eq!(
            refused_person["diagnostics"][0]["code"],
            "UNKNOWN_REFERENCE"
        );
        assert_eq!(
            refused_person["diagnostics"][0]["path"],
            "/facts/0/known_by/0"
        );

        let mut party_knows = with_cold(with_maren(corridor()));
        party_knows["party"] = json!([{"id": "ada", "name": "Ada"}]);
        party_knows["facts"][0]["known_by"] = json!(["ada"]);
        let kept_party = parsed(&import_scenario(&party_knows.to_string()));
        assert_eq!(kept_party["ok"], true, "{kept_party}");
        assert_eq!(
            kept_party["document"]["facts"][0]["known_by"],
            json!(["ada"])
        );

        let mut kind = with_cold(with_maren(corridor()));
        kind["facts"][0]["kind"] = json!("rumour");
        let refused_kind = parsed(&import_scenario(&kind.to_string()));
        assert_eq!(refused_kind["ok"], json!(false));
        assert!(refused_kind.get("document").is_none());
        assert_eq!(refused_kind["diagnostics"][0]["code"], "UNSUPPORTED_FACT");
        assert_eq!(refused_kind["diagnostics"][0]["path"], "/facts/0/kind");

        let mut duplicate = with_cold(with_maren(corridor()));
        duplicate["facts"][1]["id"] = json!("cold-began");
        let refused_duplicate = parsed(&import_scenario(&duplicate.to_string()));
        assert_eq!(refused_duplicate["ok"], json!(false));
        assert!(refused_duplicate.get("document").is_none());
        assert_eq!(
            refused_duplicate["diagnostics"][0]["code"],
            "DUPLICATE_FACT"
        );
        assert_eq!(refused_duplicate["diagnostics"][0]["path"], "/facts/1/id");
    }

    fn with_aims(mut source: Value) -> Value {
        source["objectives"] = json!([
            {
                "name": "Learn why the fires died",
                "description": "Discover the cause of the cold.",
                "requires_fact": "cold-began"
            },
            {"name": "Reach the Hollow"}
        ]);
        source
    }

    #[test]
    fn scenario_objectives_round_trip_the_name_the_file_gave() {
        let imported = parsed(&import_scenario(
            &with_aims(with_cold(with_maren(corridor()))).to_string(),
        ));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = &imported["document"];
        assert_eq!(document["objectives"].as_array().unwrap().len(), 2);
        let learn = &document["objectives"][0];
        assert_eq!(learn["name"], "Learn why the fires died");
        assert_eq!(learn["description"], "Discover the cause of the cold.");
        assert_eq!(learn["requires_fact"], "cold-began");
        let reach = &document["objectives"][1];
        assert_eq!(reach["name"], "Reach the Hollow");
        assert!(reach.get("description").is_none());
        assert!(reach.get("requires_fact").is_none());
        assert_eq!(
            document["facts"][0]["text"],
            "The cold began three nights ago."
        );
        assert!(document.get("party").is_none());

        let exported = parsed(&export_scenario(&document.to_string(), "json"));
        assert_eq!(
            parsed(&import_scenario(exported["body"].as_str().unwrap()))["document"],
            *document
        );
        let compiled = parsed(&crate::compile_json(&document.to_string()).unwrap());
        assert_eq!(compiled["plan"], Value::Null);
    }

    #[test]
    fn an_objective_without_a_name_or_an_unknown_fact_is_not_imported() {
        let mut missing_name = with_aims(with_cold(with_maren(corridor())));
        missing_name["objectives"][0]
            .as_object_mut()
            .unwrap()
            .remove("name");
        let refused_name = parsed(&import_scenario(&missing_name.to_string()));
        assert_eq!(refused_name["ok"], json!(false));
        assert!(refused_name.get("document").is_none());
        assert_eq!(refused_name["diagnostics"][0]["path"], "/objectives/0/name");
        assert_eq!(refused_name["diagnostics"][0]["code"], "MISSING_FIELD");

        let mut unknown_fact = with_aims(with_cold(with_maren(corridor())));
        unknown_fact["objectives"][0]["requires_fact"] = json!("missing-fact");
        let refused_fact = parsed(&import_scenario(&unknown_fact.to_string()));
        assert_eq!(refused_fact["ok"], json!(false));
        assert!(refused_fact.get("document").is_none());
        assert_eq!(refused_fact["diagnostics"][0]["code"], "UNKNOWN_REFERENCE");
        assert_eq!(
            refused_fact["diagnostics"][0]["path"],
            "/objectives/0/requires_fact"
        );

        let mut duplicate = with_aims(with_cold(with_maren(corridor())));
        duplicate["objectives"][1]["name"] = json!("Learn why the fires died");
        let refused_duplicate = parsed(&import_scenario(&duplicate.to_string()));
        assert_eq!(refused_duplicate["ok"], json!(false));
        assert!(refused_duplicate.get("document").is_none());
        assert_eq!(
            refused_duplicate["diagnostics"][0]["code"],
            "DUPLICATE_OBJECTIVE"
        );
        assert_eq!(
            refused_duplicate["diagnostics"][0]["path"],
            "/objectives/1/name"
        );
    }

    fn with_ring(mut source: Value) -> Value {
        source["items"] = json!([
            {
                "id": "ring",
                "template_id": "ring",
                "name": "Signet Ring of the Hollow",
                "kind": "clue",
                "at": "square"
            },
            {
                "id": "hearth-charm",
                "template_id": "hearth-charm",
                "name": "Hearth Charm",
                "kind": "consumable",
                "effect": {"heal": 3}
            }
        ]);
        source
    }

    #[test]
    fn scenario_items_round_trip_without_filling_an_effect() {
        let imported = parsed(&import_scenario(&with_ring(corridor()).to_string()));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = &imported["document"];
        assert_eq!(document["items"].as_array().unwrap().len(), 2);
        let ring = &document["items"][0];
        assert_eq!(ring["id"], "ring");
        assert_eq!(ring["name"], "Signet Ring of the Hollow");
        assert_eq!(ring["template_id"], "ring");
        assert_eq!(ring["kind"], "clue");
        assert_eq!(ring["at"], "square");
        assert!(ring.get("effect").is_none());
        let charm = &document["items"][1];
        assert_eq!(charm["effect"], json!({"heal": 3}));
        assert!(charm.get("at").is_none());
        assert!(document.get("party").is_none());

        let mut only_template = corridor();
        only_template["items"] = json!([{
            "id": "ring",
            "name": "Signet Ring of the Hollow",
            "template_id": "ring"
        }]);
        let kept = parsed(&import_scenario(&only_template.to_string()));
        assert_eq!(kept["ok"], true, "{kept}");
        let item = &kept["document"]["items"][0];
        assert_eq!(item["template_id"], "ring");
        assert!(item.get("kind").is_none());
        assert!(item.get("effect").is_none());
        assert_eq!(kept["document"]["items"].as_array().unwrap().len(), 1);

        let exported = parsed(&export_scenario(&document.to_string(), "yaml"));
        assert_eq!(
            parsed(&import_scenario(exported["body"].as_str().unwrap()))["document"],
            *document
        );
        let compiled = parsed(&crate::compile_json(&document.to_string()).unwrap());
        assert_eq!(compiled["plan"], Value::Null);
    }

    #[test]
    fn an_item_without_a_name_or_an_unknown_place_is_not_imported() {
        let mut missing_name = with_ring(corridor());
        missing_name["items"][0]
            .as_object_mut()
            .unwrap()
            .remove("name");
        let refused_name = parsed(&import_scenario(&missing_name.to_string()));
        assert_eq!(refused_name["ok"], json!(false));
        assert!(refused_name.get("document").is_none());
        assert_eq!(refused_name["diagnostics"][0]["path"], "/items/0/name");
        assert_eq!(refused_name["diagnostics"][0]["code"], "MISSING_FIELD");

        let mut unknown_place = with_ring(corridor());
        unknown_place["items"][0]["at"] = json!("hollow");
        let refused_place = parsed(&import_scenario(&unknown_place.to_string()));
        assert_eq!(refused_place["ok"], json!(false));
        assert!(refused_place.get("document").is_none());
        assert_eq!(refused_place["diagnostics"][0]["code"], "UNKNOWN_REFERENCE");
        assert_eq!(refused_place["diagnostics"][0]["path"], "/items/0/at");

        let mut duplicate = with_ring(corridor());
        duplicate["items"][1]["id"] = json!("ring");
        let refused_duplicate = parsed(&import_scenario(&duplicate.to_string()));
        assert_eq!(refused_duplicate["ok"], json!(false));
        assert!(refused_duplicate.get("document").is_none());
        assert_eq!(
            refused_duplicate["diagnostics"][0]["code"],
            "DUPLICATE_ITEM"
        );
        assert_eq!(refused_duplicate["diagnostics"][0]["path"], "/items/1/id");
    }

    fn with_lines(mut source: Value) -> Value {
        source["npcs"] = json!([{
            "id": "halven",
            "name": "Guard Halven",
            "location": "bridge",
            "lines": {
                "ask": "Orders forbid passage past the bridge.",
                "stay": "You tell him to go.",
                "plea_fail": "  ",
                "knife_dc": 12
            }
        }]);
        source["party"] = json!([{
            "id": "pc",
            "name": "Vessa"
        }]);
        source
    }

    #[test]
    fn dialogue_lines_round_trip_without_authoring_a_missing_line() {
        let imported = parsed(&import_scenario(&with_lines(corridor()).to_string()));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = &imported["document"];
        let lines = &document["npcs"][0]["lines"];
        assert_eq!(lines["ask"], "Orders forbid passage past the bridge.");
        assert_eq!(lines["stay"], "You tell him to go.");
        assert!(lines.get("plea_fail").is_none());
        assert!(lines.get("knife_dc").is_none());
        assert!(lines.get("knife_force").is_none());
        assert_eq!(lines.as_object().unwrap().len(), 2);
        assert!(document["npcs"][0].get("hp").is_none());
        assert_eq!(document["party"], json!([{"id": "pc", "name": "Vessa"}]));
        assert!(document["party"][0].get("hp").is_none());

        let mut only_blank = corridor();
        only_blank["npcs"] = json!([{
            "id": "halven",
            "name": "Guard Halven",
            "lines": {"plea_fail": " "}
        }]);
        let kept = parsed(&import_scenario(&only_blank.to_string()));
        assert_eq!(kept["ok"], true, "{kept}");
        assert!(kept["document"]["npcs"][0].get("lines").is_none());

        let exported = parsed(&export_scenario(&document.to_string(), "yaml"));
        assert_eq!(
            parsed(&import_scenario(exported["body"].as_str().unwrap()))["document"],
            *document
        );
        let compiled = parsed(&crate::compile_json(&document.to_string()).unwrap());
        assert_eq!(compiled["plan"], Value::Null);
    }

    #[test]
    fn a_line_without_a_name_or_a_list_of_lines_is_not_imported() {
        let mut missing_name = with_lines(corridor());
        let lines = missing_name["npcs"][0]["lines"].as_object_mut().unwrap();
        let ask = lines.remove("ask").unwrap();
        lines.insert(" ".to_string(), ask);
        let refused_name = parsed(&import_scenario(&missing_name.to_string()));
        assert_eq!(refused_name["ok"], json!(false));
        assert!(refused_name.get("document").is_none());
        assert_eq!(refused_name["diagnostics"][0]["path"], "/npcs/0/lines");
        assert_eq!(refused_name["diagnostics"][0]["code"], "MISSING_FIELD");

        let mut listed = with_lines(corridor());
        listed["npcs"][0]["lines"] = json!(["Orders forbid passage past the bridge."]);
        let refused_list = parsed(&import_scenario(&listed.to_string()));
        assert_eq!(refused_list["ok"], json!(false));
        assert!(refused_list.get("document").is_none());
        assert_eq!(refused_list["diagnostics"][0]["code"], "INVALID_PERSON");
        assert_eq!(refused_list["diagnostics"][0]["path"], "/npcs/0/lines");

        let mut duplicate = with_lines(corridor());
        duplicate["npcs"][0]["lines"]["ask "] = json!("A second ask.");
        let refused_duplicate = parsed(&import_scenario(&duplicate.to_string()));
        assert_eq!(refused_duplicate["ok"], json!(false));
        assert!(refused_duplicate.get("document").is_none());
        assert_eq!(
            refused_duplicate["diagnostics"][0]["code"],
            "DUPLICATE_LINE"
        );
        assert_eq!(
            refused_duplicate["diagnostics"][0]["path"],
            "/npcs/0/lines/ask"
        );
    }

    fn with_hearth_check(mut source: Value) -> Value {
        source["locations"][0]["features"] = json!([{
            "id": "hearth",
            "name": "The Cold Hearth",
            "text": "The stones are cold to the touch.",
            "check": {"ability": "Might", "dc": 12, "partial": 3, "tag": "force"},
            "sounds": {"fail": "sfx-hearth-fail.mp3", "open": "sfx-hearth-open.mp3"}
        }]);
        source["locations"][1]["features"] = json!([{
            "id": "span",
            "name": "The Span",
            "description": "A low stone bridge."
        }]);
        source
    }

    #[test]
    fn feature_checks_and_sound_names_round_trip_without_inventing_either() {
        let imported = parsed(&import_scenario(&with_hearth_check(corridor()).to_string()));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = &imported["document"];
        let hearth = &document["locations"][0]["features"][0];
        assert_eq!(hearth["check"]["ability"], "Might");
        assert_eq!(hearth["check"]["dc"], 12);
        assert_eq!(hearth["check"]["partial"], 3);
        assert_eq!(hearth["check"]["tag"], "force");
        assert_eq!(hearth["sounds"]["fail"], "sfx-hearth-fail.mp3");
        assert_eq!(hearth["sounds"]["open"], "sfx-hearth-open.mp3");
        assert_eq!(hearth["sounds"].as_object().unwrap().len(), 2);
        let span = &document["locations"][1]["features"][0];
        assert!(span.get("check").is_none());
        assert!(span.get("sounds").is_none());
        assert!(document.get("party").is_none());

        let mut ability_only = corridor();
        ability_only["locations"][0]["features"] = json!([{
            "id": "hearth",
            "name": "The Cold Hearth",
            "check": {"ability": "Might"},
            "sounds": {"fail": " "}
        }]);
        let kept = parsed(&import_scenario(&ability_only.to_string()));
        assert_eq!(kept["ok"], true, "{kept}");
        let check = &kept["document"]["locations"][0]["features"][0];
        assert_eq!(check["check"]["ability"], "Might");
        assert!(check["check"].get("dc").is_none());
        assert!(check["check"].get("partial").is_none());
        assert!(check["check"].get("tag").is_none());
        assert!(check.get("sounds").is_none());

        let exported = parsed(&export_scenario(&document.to_string(), "yaml"));
        assert_eq!(
            parsed(&import_scenario(exported["body"].as_str().unwrap()))["document"],
            *document
        );
        let compiled = parsed(&crate::compile_json(&document.to_string()).unwrap());
        assert_eq!(compiled["plan"], Value::Null);
    }

    #[test]
    fn a_check_without_an_ability_or_a_sound_path_is_not_imported() {
        let mut missing_ability = with_hearth_check(corridor());
        missing_ability["locations"][0]["features"][0]["check"]
            .as_object_mut()
            .unwrap()
            .remove("ability");
        let refused_ability = parsed(&import_scenario(&missing_ability.to_string()));
        assert_eq!(refused_ability["ok"], json!(false));
        assert!(refused_ability.get("document").is_none());
        assert_eq!(
            refused_ability["diagnostics"][0]["path"],
            "/locations/0/features/0/check/ability"
        );
        assert_eq!(refused_ability["diagnostics"][0]["code"], "MISSING_FIELD");

        let mut path = with_hearth_check(corridor());
        path["locations"][0]["features"][0]["sounds"]["fail"] = json!("../sfx-hearth-fail.mp3");
        let refused_path = parsed(&import_scenario(&path.to_string()));
        assert_eq!(refused_path["ok"], json!(false));
        assert!(refused_path.get("document").is_none());
        assert_eq!(refused_path["diagnostics"][0]["code"], "UNSAFE_ASSET");
        assert_eq!(
            refused_path["diagnostics"][0]["path"],
            "/locations/0/features/0/sounds/fail"
        );

        let mut prose = with_hearth_check(corridor());
        prose["locations"][0]["features"][0]["check"]["prose"] = json!("The lid holds.");
        let kept_prose = parsed(&import_scenario(&prose.to_string()));
        assert_eq!(kept_prose["ok"], true, "{kept_prose}");
        assert_eq!(
            kept_prose["document"]["locations"][0]["features"][0]["check"]["prose"],
            "The lid holds."
        );
    }

    fn with_guard(mut source: Value) -> Value {
        source["encounters"] = json!([{
            "id": "bridge-guard",
            "name": "The Bridge Guard",
            "trigger": "the party tries to pass the bridge",
            "location": "bridge",
            "note": "This is primarily a negotiation.",
            "enemies": [
                {
                    "name": "Guard Halven",
                    "template_id": "guard-halven",
                    "hp": 14,
                    "ac": 13,
                    "to_hit": 1,
                    "damage": "1d6"
                },
                {"name": "Ashward", "template_id": "ashward"}
            ],
            "reward": ["passage to the Hollow"]
        }]);
        source["party"] = json!([{
            "id": "pc",
            "name": "Vessa",
            "hp": 12
        }]);
        source
    }

    #[test]
    fn scenario_encounters_round_trip_without_filling_hit_points() {
        let imported = parsed(&import_scenario(&with_guard(corridor()).to_string()));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = &imported["document"];
        assert_eq!(
            document["party"],
            json!([{"id": "pc", "name": "Vessa", "hp": 12}])
        );
        assert!(document["party"][0].get("ac").is_none());
        let encounter = &document["encounters"][0];
        assert_eq!(encounter["id"], "bridge-guard");
        assert_eq!(encounter["name"], "The Bridge Guard");
        assert_eq!(encounter["trigger"], "the party tries to pass the bridge");
        assert_eq!(encounter["location"], "bridge");
        assert_eq!(encounter["note"], "This is primarily a negotiation.");
        assert_eq!(encounter["reward"], json!(["passage to the Hollow"]));
        let halven = &encounter["enemies"][0];
        assert_eq!(halven["name"], "Guard Halven");
        assert_eq!(halven["template_id"], "guard-halven");
        assert_eq!(halven["hp"], 14);
        assert_eq!(halven["ac"], 13);
        assert_eq!(halven["to_hit"], 1);
        assert_eq!(halven["damage"], "1d6");
        let ashward = &encounter["enemies"][1];
        assert_eq!(ashward["name"], "Ashward");
        assert_eq!(ashward["template_id"], "ashward");
        assert!(ashward.get("hp").is_none());
        assert!(ashward.get("ac").is_none());
        assert!(ashward.get("damage").is_none());

        let exported = parsed(&export_scenario(&document.to_string(), "yaml"));
        assert_eq!(
            parsed(&import_scenario(exported["body"].as_str().unwrap()))["document"],
            *document
        );
        let compiled = parsed(&crate::compile_json(&document.to_string()).unwrap());
        assert_eq!(compiled["plan"], Value::Null);
    }

    #[test]
    fn an_encounter_without_a_name_or_an_unknown_place_is_not_imported() {
        let mut missing_name = with_guard(corridor());
        missing_name["encounters"][0]
            .as_object_mut()
            .unwrap()
            .remove("name");
        let refused_name = parsed(&import_scenario(&missing_name.to_string()));
        assert_eq!(refused_name["ok"], json!(false));
        assert!(refused_name.get("document").is_none());
        assert_eq!(refused_name["diagnostics"][0]["path"], "/encounters/0/name");
        assert_eq!(refused_name["diagnostics"][0]["code"], "MISSING_FIELD");

        let mut unknown_place = with_guard(corridor());
        unknown_place["encounters"][0]["location"] = json!("hollow");
        let refused_place = parsed(&import_scenario(&unknown_place.to_string()));
        assert_eq!(refused_place["ok"], json!(false));
        assert!(refused_place.get("document").is_none());
        assert_eq!(refused_place["diagnostics"][0]["code"], "UNKNOWN_REFERENCE");
        assert_eq!(
            refused_place["diagnostics"][0]["path"],
            "/encounters/0/location"
        );

        let mut attacks = with_guard(corridor());
        attacks["encounters"][0]["enemies"][0]["attacks"] = json!([{"name": "Strike"}]);
        let refused_attacks = parsed(&import_scenario(&attacks.to_string()));
        assert_eq!(refused_attacks["ok"], json!(false));
        assert!(refused_attacks.get("document").is_none());
        assert_eq!(refused_attacks["diagnostics"][0]["code"], "MISSING_FIELD");
        assert_eq!(
            refused_attacks["diagnostics"][0]["path"],
            "/encounters/0/enemies/0/attacks/0/id"
        );
    }

    fn with_journal(mut source: Value) -> Value {
        source["locations"][0]["features"] = json!([{
            "id": "hearth",
            "name": "The Cold Hearth"
        }]);
        source["items"] = json!([{
            "id": "ring",
            "name": "Signet Ring of the Hollow"
        }]);
        source["journal"] = json!([
            {
                "id": "cold-night",
                "title": "The Cold Night",
                "text": "The hearths have gone cold.",
                "unlock": {"on": "start"}
            },
            {
                "id": "blank-page",
                "title": "Unwritten",
                "text": " "
            },
            {
                "id": "hearth-note",
                "text": "The stones remember the fire.",
                "unlock": {"on": "examine", "feature": "hearth"},
                "expands": "cold-night"
            },
            {
                "id": "guard-seen",
                "text": "Halven stands on the bridge.",
                "unlock": {"on": "see_enemy", "enemy": "bridge-guard", "stage": 1}
            }
        ]);
        source
    }

    #[test]
    fn journal_entries_round_trip_without_authoring_a_missing_line() {
        let imported = parsed(&import_scenario(
            &with_journal(with_guard(corridor())).to_string(),
        ));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = &imported["document"];
        assert_eq!(
            document["party"],
            json!([{"id": "pc", "name": "Vessa", "hp": 12}])
        );
        assert_eq!(document["journal"].as_array().unwrap().len(), 3);
        assert_eq!(document["journal"][0]["id"], "cold-night");
        assert_eq!(document["journal"][0]["title"], "The Cold Night");
        assert_eq!(
            document["journal"][0]["text"],
            "The hearths have gone cold."
        );
        assert_eq!(document["journal"][0]["unlock"]["on"], "start");
        assert!(document["journal"][0]["unlock"].get("feature").is_none());
        let ids: Vec<&str> = document["journal"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["id"].as_str().unwrap())
            .collect();
        assert!(!ids.contains(&"blank-page"));
        assert_eq!(document["journal"][1]["expands"], "cold-night");
        assert_eq!(document["journal"][1]["unlock"]["feature"], "hearth");
        assert!(document["journal"][1].get("title").is_none());
        assert_eq!(document["journal"][2]["unlock"]["enemy"], "bridge-guard");
        assert_eq!(document["journal"][2]["unlock"]["stage"], 1);

        let exported = parsed(&export_scenario(&document.to_string(), "json"));
        assert_eq!(
            parsed(&import_scenario(exported["body"].as_str().unwrap()))["document"],
            *document
        );
        let compiled = parsed(&crate::compile_json(&document.to_string()).unwrap());
        assert_eq!(compiled["plan"], Value::Null);
    }

    #[test]
    fn a_journal_entry_without_an_id_or_an_unknown_feature_is_not_imported() {
        let mut missing_id = with_journal(with_guard(corridor()));
        missing_id["journal"][0]
            .as_object_mut()
            .unwrap()
            .remove("id");
        let refused_id = parsed(&import_scenario(&missing_id.to_string()));
        assert_eq!(refused_id["ok"], json!(false));
        assert!(refused_id.get("document").is_none());
        assert_eq!(refused_id["diagnostics"][0]["path"], "/journal/0/id");
        assert_eq!(refused_id["diagnostics"][0]["code"], "MISSING_FIELD");

        let mut unknown_feature = with_journal(with_guard(corridor()));
        unknown_feature["journal"][2]["unlock"]["feature"] = json!("span");
        let refused_feature = parsed(&import_scenario(&unknown_feature.to_string()));
        assert_eq!(refused_feature["ok"], json!(false));
        assert!(refused_feature.get("document").is_none());
        assert_eq!(
            refused_feature["diagnostics"][0]["code"],
            "UNKNOWN_REFERENCE"
        );
        assert_eq!(
            refused_feature["diagnostics"][0]["path"],
            "/journal/1/unlock/feature"
        );

        let mut sibling = corridor();
        sibling["journal_file"] = json!("minster_journal.yaml");
        sibling["art"] = json!("corridor.yaml|cover.png");
        let kept_file = parsed(&import_scenario(&sibling.to_string()));
        assert_eq!(kept_file["ok"], true, "{kept_file}");
        assert_eq!(
            kept_file["document"]["journal_file"],
            "minster_journal.yaml"
        );
        assert_eq!(kept_file["document"]["art"], "corridor.yaml|cover.png");
        assert!(kept_file["document"].get("journal").is_none());

        let mut escaped = corridor();
        escaped["journal_file"] = json!("../minster_journal.yaml");
        let refused_file = parsed(&import_scenario(&escaped.to_string()));
        assert_eq!(refused_file["ok"], json!(false));
        assert!(refused_file.get("document").is_none());
        assert_eq!(refused_file["diagnostics"][0]["code"], "UNSAFE_ASSET");
        assert_eq!(refused_file["diagnostics"][0]["path"], "/journal_file");
    }

    fn with_vessa(mut source: Value) -> Value {
        source["items"] = json!([
            {"id": "ring", "name": "Signet Ring of the Hollow"},
            {"id": "hearth-charm", "name": "Hearth Charm"}
        ]);
        source["party"] = json!([
            {
                "id": "pc",
                "name": "Vessa",
                "hp": 12,
                "ac": 12,
                "to_hit": 2,
                "damage": "1d6+2",
                "portrait": "vessa.jpg",
                "inventory": ["ring", "hearth-charm"],
                "background": "A traveller from the cold woods.",
                "look": "A patched cloak."
            },
            {"id": "bo", "name": "Bo"}
        ]);
        source
    }

    #[test]
    fn party_members_round_trip_without_filling_hit_points() {
        let imported = parsed(&import_scenario(&with_vessa(corridor()).to_string()));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = &imported["document"];
        let vessa = &document["party"][0];
        assert_eq!(vessa["id"], "pc");
        assert_eq!(vessa["name"], "Vessa");
        assert_eq!(vessa["hp"], 12);
        assert_eq!(vessa["ac"], 12);
        assert_eq!(vessa["to_hit"], 2);
        assert_eq!(vessa["damage"], "1d6+2");
        assert_eq!(vessa["portrait"], "vessa.jpg");
        assert_eq!(vessa["inventory"], json!(["ring", "hearth-charm"]));
        assert_eq!(vessa["background"], "A traveller from the cold woods.");
        assert_eq!(vessa["look"], "A patched cloak.");
        assert!(vessa.get("max_hp").is_none());
        assert_eq!(document["party"][1], json!({"id": "bo", "name": "Bo"}));
        assert!(document["party"][1].get("hp").is_none());
        assert!(document["party"][1].get("ac").is_none());
        assert_eq!(document["items"][0]["id"], "ring");
        assert_eq!(document["starting_location"], "square");

        let mut only_name = corridor();
        only_name["party"] = json!([{"id": "pc", "name": "Vessa"}]);
        let kept = parsed(&import_scenario(&only_name.to_string()));
        assert_eq!(kept["ok"], true, "{kept}");
        assert_eq!(kept["document"]["party"][0]["name"], "Vessa");
        assert!(kept["document"]["party"][0].get("hp").is_none());
        assert!(kept["document"]["party"][0].get("inventory").is_none());

        let exported = parsed(&export_scenario(&document.to_string(), "yaml"));
        assert_eq!(
            parsed(&import_scenario(exported["body"].as_str().unwrap()))["document"],
            *document
        );
        let compiled = parsed(&crate::compile_json(&document.to_string()).unwrap());
        assert_eq!(compiled["plan"], Value::Null);
    }

    #[test]
    fn a_party_member_without_a_name_or_an_unknown_item_is_not_imported() {
        let mut missing_name = with_vessa(corridor());
        missing_name["party"][0]
            .as_object_mut()
            .unwrap()
            .remove("name");
        let refused_name = parsed(&import_scenario(&missing_name.to_string()));
        assert_eq!(refused_name["ok"], json!(false));
        assert!(refused_name.get("document").is_none());
        assert_eq!(refused_name["diagnostics"][0]["path"], "/party/0/name");
        assert_eq!(refused_name["diagnostics"][0]["code"], "MISSING_FIELD");

        let mut unknown_item = with_vessa(corridor());
        unknown_item["party"][0]["inventory"] = json!(["lantern"]);
        let refused_item = parsed(&import_scenario(&unknown_item.to_string()));
        assert_eq!(refused_item["ok"], json!(false));
        assert!(refused_item.get("document").is_none());
        assert_eq!(refused_item["diagnostics"][0]["code"], "UNKNOWN_REFERENCE");
        assert_eq!(
            refused_item["diagnostics"][0]["path"],
            "/party/0/inventory/0"
        );

        let mut portrait = with_vessa(corridor());
        portrait["party"][0]["portrait"] = json!("portraits/vessa.jpg");
        let refused_portrait = parsed(&import_scenario(&portrait.to_string()));
        assert_eq!(refused_portrait["ok"], json!(false));
        assert!(refused_portrait.get("document").is_none());
        assert_eq!(refused_portrait["diagnostics"][0]["code"], "UNSAFE_ASSET");
        assert_eq!(
            refused_portrait["diagnostics"][0]["path"],
            "/party/0/portrait"
        );

        let mut duplicate = with_vessa(corridor());
        duplicate["party"][1]["id"] = json!("pc");
        let refused_duplicate = parsed(&import_scenario(&duplicate.to_string()));
        assert_eq!(refused_duplicate["ok"], json!(false));
        assert!(refused_duplicate.get("document").is_none());
        assert_eq!(
            refused_duplicate["diagnostics"][0]["code"],
            "DUPLICATE_PARTY"
        );
        assert_eq!(refused_duplicate["diagnostics"][0]["path"], "/party/1/id");

        let mut dice = with_vessa(corridor());
        dice["party"][0]["dice"] = json!([{
            "id": "iron",
            "faces": [{"might": 1}, null, 0, "blank", {}]
        }]);
        dice["party"][0]["skills"] = json!({"climb": 2});
        let kept = parsed(&import_scenario(&dice.to_string()));
        assert_eq!(kept["ok"], true, "{kept}");
        assert_eq!(
            kept["document"]["party"][0]["dice"],
            json!([{
                "id": "iron",
                "faces": [{"might": 1}, null, 0, "blank", {}]
            }])
        );
        assert_eq!(kept["document"]["party"][0]["skills"], json!({"climb": 2}));
        assert_eq!(kept["document"]["starting_location"], "square");
        let exported = parsed(&export_scenario(&kept["document"].to_string(), "yaml"));
        assert_eq!(
            parsed(&import_scenario(exported["body"].as_str().unwrap()))["document"],
            kept["document"]
        );
    }

    fn with_sheet(mut source: Value) -> Value {
        source["party"] = json!([{
            "id": "pc",
            "name": "Vessa",
            "dice": [{
                "id": "iron",
                "faces": [{"might": 1}, {"wit": 1}, null, {}]
            }],
            "skills": {"climb": 2, "listen": 1},
            "abilities": {"might": 2, "wit": 1}
        }]);
        source
    }

    #[test]
    fn party_dice_and_sheet_maps_round_trip_without_filling_a_missing_map() {
        let imported = parsed(&import_scenario(&with_sheet(corridor()).to_string()));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = &imported["document"];
        let member = &document["party"][0];
        assert_eq!(member["id"], "pc");
        assert_eq!(member["name"], "Vessa");
        assert_eq!(
            member["dice"],
            json!([{
                "id": "iron",
                "faces": [{"might": 1}, {"wit": 1}, null, {}]
            }])
        );
        assert_eq!(member["skills"], json!({"climb": 2, "listen": 1}));
        assert_eq!(member["abilities"], json!({"might": 2, "wit": 1}));
        assert!(member.get("hp").is_none());
        assert!(member.get("aspects").is_none());
        assert_eq!(document["starting_location"], "square");
        assert_eq!(document["locations"][0]["id"], "square");

        let mut only_name = corridor();
        only_name["party"] = json!([{"id": "pc", "name": "Vessa"}]);
        let kept = parsed(&import_scenario(&only_name.to_string()));
        assert_eq!(kept["ok"], true, "{kept}");
        assert!(kept["document"]["party"][0].get("hp").is_none());
        assert!(kept["document"]["party"][0].get("skills").is_none());
        assert!(kept["document"]["party"][0].get("dice").is_none());

        let exported_json = parsed(&export_scenario(&document.to_string(), "json"));
        let exported_yaml = parsed(&export_scenario(&document.to_string(), "yaml"));
        assert_eq!(
            parsed(&import_scenario(exported_json["body"].as_str().unwrap()))["document"],
            *document
        );
        assert_eq!(
            parsed(&import_scenario(exported_yaml["body"].as_str().unwrap()))["document"],
            *document
        );
        let compiled = parsed(&crate::compile_json(&document.to_string()).unwrap());
        assert_eq!(compiled["plan"], Value::Null);
    }

    #[test]
    fn a_malformed_die_is_not_imported() {
        let mut missing_id = with_sheet(corridor());
        missing_id["party"][0]["dice"][0]
            .as_object_mut()
            .unwrap()
            .remove("id");
        let refused_id = parsed(&import_scenario(&missing_id.to_string()));
        assert_eq!(refused_id["ok"], json!(false));
        assert!(refused_id.get("document").is_none());
        assert_eq!(refused_id["diagnostics"][0]["path"], "/party/0/dice/0/id");
        assert_eq!(refused_id["diagnostics"][0]["code"], "MISSING_FIELD");

        let mut duplicate = with_sheet(corridor());
        duplicate["party"][0]["dice"] = json!([
            {"id": "iron", "faces": [{"might": 1}]},
            {"id": "iron", "faces": [null]}
        ]);
        let refused_duplicate = parsed(&import_scenario(&duplicate.to_string()));
        assert_eq!(refused_duplicate["ok"], json!(false));
        assert!(refused_duplicate.get("document").is_none());
        assert_eq!(refused_duplicate["diagnostics"][0]["code"], "DUPLICATE_DIE");
        assert_eq!(
            refused_duplicate["diagnostics"][0]["path"],
            "/party/0/dice/1/id"
        );

        let mut bare = with_sheet(corridor());
        bare["party"][0]["dice"][0]["faces"] = json!([1]);
        let refused_face = parsed(&import_scenario(&bare.to_string()));
        assert_eq!(refused_face["ok"], json!(false));
        assert!(refused_face.get("document").is_none());
        assert_eq!(refused_face["diagnostics"][0]["code"], "INVALID_PARTY");
        assert_eq!(
            refused_face["diagnostics"][0]["path"],
            "/party/0/dice/0/faces/0"
        );

        let mut fraction = with_sheet(corridor());
        fraction["party"][0]["dice"][0]["faces"] = json!([{"might": 1.5}]);
        let refused_point = parsed(&import_scenario(&fraction.to_string()));
        assert_eq!(refused_point["ok"], json!(false));
        assert!(refused_point.get("document").is_none());
        assert_eq!(refused_point["diagnostics"][0]["code"], "INVALID_PARTY");
        assert_eq!(
            refused_point["diagnostics"][0]["path"],
            "/party/0/dice/0/faces/0/might"
        );
        assert_eq!(
            parsed(&import_scenario(&corridor().to_string()))["document"]["starting_location"],
            "square"
        );
    }

    fn with_guard_reactions(mut source: Value) -> Value {
        source["reactions"] = json!([
            {
                "id": "block",
                "name": "Block",
                "cost": {"might": 1},
                "defence": 2
            },
            {
                "id": "dodge",
                "name": "Dodge",
                "cost": {"wit": 1},
                "defence": 2
            }
        ]);
        source
    }

    #[test]
    fn scenario_reactions_round_trip_without_inventing_a_cost() {
        let imported = parsed(&import_scenario(
            &with_guard_reactions(corridor()).to_string(),
        ));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = &imported["document"];
        assert_eq!(document["reactions"][0]["id"], "block");
        assert_eq!(document["reactions"][0]["name"], "Block");
        assert_eq!(document["reactions"][0]["cost"], json!({"might": 1}));
        assert_eq!(document["reactions"][0]["defence"], 2);
        assert_eq!(document["reactions"][1]["id"], "dodge");
        assert_eq!(document["starting_location"], "square");

        let mut empty = corridor();
        empty["reactions"] = json!([]);
        let kept = parsed(&import_scenario(&empty.to_string()));
        assert_eq!(kept["ok"], true, "{kept}");
        assert!(kept["document"].get("reactions").is_none());

        let mut missing_defence = corridor();
        missing_defence["reactions"] = json!([{"id": "block", "name": "Block"}]);
        let kept_missing = parsed(&import_scenario(&missing_defence.to_string()));
        assert_eq!(kept_missing["ok"], true, "{kept_missing}");
        assert!(kept_missing["document"]["reactions"][0]
            .get("cost")
            .is_none());
        assert!(kept_missing["document"]["reactions"][0]
            .get("defence")
            .is_none());

        let exported = parsed(&export_scenario(&document.to_string(), "yaml"));
        assert_eq!(
            parsed(&import_scenario(exported["body"].as_str().unwrap()))["document"],
            *document
        );
        let compiled = parsed(&crate::compile_json(&document.to_string()).unwrap());
        assert_eq!(compiled["plan"], Value::Null);
    }

    #[test]
    fn a_reaction_without_an_id_or_a_malformed_cost_is_not_imported() {
        let mut missing_id = with_guard_reactions(corridor());
        missing_id["reactions"][0]
            .as_object_mut()
            .unwrap()
            .remove("id");
        let refused_id = parsed(&import_scenario(&missing_id.to_string()));
        assert_eq!(refused_id["ok"], json!(false));
        assert!(refused_id.get("document").is_none());
        assert_eq!(refused_id["diagnostics"][0]["path"], "/reactions/0/id");
        assert_eq!(refused_id["diagnostics"][0]["code"], "MISSING_FIELD");

        let mut duplicate = with_guard_reactions(corridor());
        duplicate["reactions"][1]["id"] = json!("block");
        let refused_duplicate = parsed(&import_scenario(&duplicate.to_string()));
        assert_eq!(refused_duplicate["ok"], json!(false));
        assert!(refused_duplicate.get("document").is_none());
        assert_eq!(
            refused_duplicate["diagnostics"][0]["code"],
            "DUPLICATE_REACTION"
        );
        assert_eq!(
            refused_duplicate["diagnostics"][0]["path"],
            "/reactions/1/id"
        );

        let mut cost = with_guard_reactions(corridor());
        cost["reactions"][0]["cost"] = json!(1);
        let refused_cost = parsed(&import_scenario(&cost.to_string()));
        assert_eq!(refused_cost["ok"], json!(false));
        assert!(refused_cost.get("document").is_none());
        assert_eq!(refused_cost["diagnostics"][0]["code"], "INVALID_REACTION");
        assert_eq!(refused_cost["diagnostics"][0]["path"], "/reactions/0/cost");

        let mut defence = with_guard_reactions(corridor());
        defence["reactions"][0]["defence"] = json!(1.5);
        let refused_defence = parsed(&import_scenario(&defence.to_string()));
        assert_eq!(refused_defence["ok"], json!(false));
        assert!(refused_defence.get("document").is_none());
        assert_eq!(
            refused_defence["diagnostics"][0]["code"],
            "INVALID_REACTION"
        );
        assert_eq!(
            refused_defence["diagnostics"][0]["path"],
            "/reactions/0/defence"
        );
    }

    fn with_attack_table(mut source: Value) -> Value {
        source["encounters"] = json!([{
            "id": "bridge-guard",
            "name": "The Bridge Guard",
            "location": "bridge",
            "enemies": [{
                "name": "Guard Halven",
                "template_id": "guard-halven",
                "hp": 14,
                "ac": 13,
                "to_hit": 1,
                "damage": "1d6",
                "attacks": [
                    {"id": "strike", "name": "Strike", "damage": "1d4"},
                    {"id": "heavy-blow", "name": "Heavy Blow", "damage": "1d6+1", "sanity": -1}
                ],
                "attack_choice": {
                    "die": "d6",
                    "table": [
                        {"range": [1, 5], "attack": "strike"},
                        {"range": [6, 6], "attack": "heavy-blow"}
                    ]
                }
            }]
        }]);
        source
    }

    #[test]
    fn encounter_attack_tables_round_trip_without_inventing_damage() {
        let imported = parsed(&import_scenario(&with_attack_table(corridor()).to_string()));
        assert_eq!(imported["ok"], true, "{imported}");
        let document = &imported["document"];
        let enemy = &document["encounters"][0]["enemies"][0];
        assert_eq!(enemy["name"], "Guard Halven");
        assert_eq!(enemy["hp"], 14);
        assert_eq!(enemy["damage"], "1d6");
        assert_eq!(
            enemy["attacks"][0],
            json!({"id": "strike", "name": "Strike", "damage": "1d4"})
        );
        assert_eq!(enemy["attacks"][1]["sanity"], -1);
        assert_eq!(enemy["attack_choice"]["die"], "d6");
        assert_eq!(
            enemy["attack_choice"]["table"][0],
            json!({"range": [1, 5], "attack": "strike"})
        );
        assert_eq!(document["starting_location"], "square");

        let mut no_damage = with_attack_table(corridor());
        no_damage["encounters"][0]["enemies"][0]["attacks"][0]
            .as_object_mut()
            .unwrap()
            .remove("damage");
        let kept = parsed(&import_scenario(&no_damage.to_string()));
        assert_eq!(kept["ok"], true, "{kept}");
        assert!(
            kept["document"]["encounters"][0]["enemies"][0]["attacks"][0]
                .get("damage")
                .is_none()
        );

        let exported = parsed(&export_scenario(&document.to_string(), "json"));
        assert_eq!(
            parsed(&import_scenario(exported["body"].as_str().unwrap()))["document"],
            *document
        );
        let compiled = parsed(&crate::compile_json(&document.to_string()).unwrap());
        assert_eq!(compiled["plan"], Value::Null);
    }

    #[test]
    fn an_attack_without_an_id_or_an_unknown_choice_is_not_imported() {
        let mut missing_id = with_attack_table(corridor());
        missing_id["encounters"][0]["enemies"][0]["attacks"][0]
            .as_object_mut()
            .unwrap()
            .remove("id");
        let refused_id = parsed(&import_scenario(&missing_id.to_string()));
        assert_eq!(refused_id["ok"], json!(false));
        assert!(refused_id.get("document").is_none());
        assert_eq!(
            refused_id["diagnostics"][0]["path"],
            "/encounters/0/enemies/0/attacks/0/id"
        );
        assert_eq!(refused_id["diagnostics"][0]["code"], "MISSING_FIELD");

        let mut duplicate = with_attack_table(corridor());
        duplicate["encounters"][0]["enemies"][0]["attacks"][1]["id"] = json!("strike");
        let refused_duplicate = parsed(&import_scenario(&duplicate.to_string()));
        assert_eq!(refused_duplicate["ok"], json!(false));
        assert!(refused_duplicate.get("document").is_none());
        assert_eq!(
            refused_duplicate["diagnostics"][0]["code"],
            "DUPLICATE_ATTACK"
        );

        let mut unknown = with_attack_table(corridor());
        unknown["encounters"][0]["enemies"][0]["attack_choice"]["table"][0]["attack"] =
            json!("bite");
        let refused_unknown = parsed(&import_scenario(&unknown.to_string()));
        assert_eq!(refused_unknown["ok"], json!(false));
        assert!(refused_unknown.get("document").is_none());
        assert_eq!(
            refused_unknown["diagnostics"][0]["code"],
            "UNKNOWN_REFERENCE"
        );
        assert_eq!(
            refused_unknown["diagnostics"][0]["path"],
            "/encounters/0/enemies/0/attack_choice/table/0/attack"
        );

        let mut orphan = with_guard(corridor());
        orphan["encounters"][0]["enemies"][0]["attack_choice"] = json!({
            "die": "d6",
            "table": [{"range": [1, 6], "attack": "strike"}]
        });
        let refused_orphan = parsed(&import_scenario(&orphan.to_string()));
        assert_eq!(refused_orphan["ok"], json!(false));
        assert!(refused_orphan.get("document").is_none());
        assert_eq!(refused_orphan["diagnostics"][0]["code"], "MISSING_FIELD");
        assert_eq!(
            refused_orphan["diagnostics"][0]["path"],
            "/encounters/0/enemies/0/attack_choice"
        );
    }
}
