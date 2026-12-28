//! Pack conversion: classify a listing, build a review queue, and keep the
//! authored YAML or JSON a local pack already contains.
//!
//! This converter does not invent a start place, a title, a ruleset, a kit
//! row, or adventure text. A pack with no authored places is refused and
//! nothing is imported. A local PDF is extracted for the printed structures
//! it already contains; a listing without a local file keeps the PDF as a
//! classified source. Credits, file names, and ids the pack already used stay
//! as they were. The host may copy accepted asset bytes.

use crate::compiler::Diagnostic;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

const IMAGE_EXT: &[&str] = &[".png", ".jpg", ".jpeg", ".webp", ".gif"];
const AUDIO_EXT: &[&str] = &[".ogg", ".mp3", ".wav", ".m4a", ".aac", ".flac", ".webm"];
const DOC_EXT: &[&str] = &[".pdf", ".txt", ".md", ".html", ".docx"];
const AUTHORED_EXT: &[&str] = &[".yaml", ".yml", ".json"];
const KIT_KINDS: &[&str] = &["items", "npcs", "enemies", "puzzles", "tokens"];

/// Classify one relative pack path. The mapping matches the review-queue
/// heuristics: action, kind, label, confidence, and slug.
pub fn classify_path(rel: &str) -> String {
    serde_json::to_string(&classify(rel)).expect("classify report")
}

/// Build a review queue from a listing. `request` is JSON:
/// `{ "files": [...], "session": "...", "ruleset": "..." }`.
pub fn build_queue_from_listing(request: &str) -> String {
    match parse_request(request) {
        Ok(value) => match queue_from_value(&value) {
            Ok(queue) => serde_json::to_string(&queue).expect("queue report"),
            Err(diagnostics) => refused(diagnostics),
        },
        Err(diagnostics) => refused(diagnostics),
    }
}

/// Convert a local pack that already contains authored files.
/// `request` is JSON:
/// `{ "files": [{ "path", "text"? }], "accepted"?: [...], "session"?: "..." }`.
/// A refusal returns diagnostics and no documents.
pub fn convert_pack(request: &str) -> String {
    match parse_request(request) {
        Ok(value) => match convert_value(&value) {
            Ok(report) => serde_json::to_string(&report).expect("convert report"),
            Err(diagnostics) => refused(diagnostics),
        },
        Err(diagnostics) => refused(diagnostics),
    }
}

/// Commit accepted authored files. Same conversion as [`convert_pack`], plus
/// the scenario file name the pack already used. The host writes the bytes.
pub fn commit_authored(request: &str) -> String {
    match parse_request(request) {
        Ok(value) => match convert_value(&value) {
            Ok(mut report) => {
                let scenario = report.get("scenario").cloned();
                let scenario_path = report.get("scenario_path").cloned();
                if let Some(document) = scenario {
                    if let Some(file) = scenario_file_name(&document, scenario_path.as_ref()) {
                        report["scenario_file"] = json!(file);
                    }
                    if let Ok(yaml) = serde_yaml::to_string(&document) {
                        report["scenario_yaml"] = json!(yaml);
                    }
                }
                if let Some(kit) = report.get("kit").cloned() {
                    if let Ok(yaml) = serde_yaml::to_string(&kit) {
                        report["kit_yaml"] = json!(yaml);
                    }
                }
                serde_json::to_string(&report).expect("commit report")
            }
            Err(diagnostics) => refused(diagnostics),
        },
        Err(diagnostics) => refused(diagnostics),
    }
}

/// Write-ready scenario document from an authored file. A missing start place
/// is refused. This does not invent a stub place, title, or ruleset.
pub fn create_scenario_file(request: &str) -> String {
    match parse_request(request) {
        Ok(value) => match authored_scenario_from_request(&value) {
            Ok(report) => serde_json::to_string(&report).expect("scenario file report"),
            Err(diagnostics) => refused(diagnostics),
        },
        Err(diagnostics) => refused(diagnostics),
    }
}

fn parse_request(request: &str) -> Result<Value, Vec<Diagnostic>> {
    serde_json::from_str(request).map_err(|err| {
        vec![diagnostic(
            "/",
            "UNREADABLE",
            format!("could not read this pack request as JSON: {err} Nothing was imported."),
        )]
    })
}

fn classify(rel: &str) -> Value {
    let normalised = rel.replace('\\', "/");
    let parts: Vec<&str> = normalised
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    let name = parts.last().copied().unwrap_or(rel);
    let stem = file_stem(name);
    let ext = file_ext(name);
    let folder = if parts.len() > 1 {
        parts[0].to_lowercase()
    } else {
        String::new()
    };
    let joined = parts
        .iter()
        .map(|part| part.to_lowercase())
        .collect::<Vec<_>>()
        .join("/");

    let mut action = "doc";
    let mut kind = "facts";
    let mut confidence: f64 = 0.55;
    let label_src = {
        let trimmed = stem.replace(['-', '_'], " ");
        let trimmed = trimmed.trim();
        if trimmed.is_empty() {
            name.to_string()
        } else {
            trimmed.to_string()
        }
    };

    if IMAGE_EXT.contains(&ext.as_str()) {
        action = "asset";
        kind = "art";
        confidence = 0.85;
        if joined.contains("portrait") || joined.contains("npc") {
            kind = "portraits";
        }
        if folder == "maps" || folder == "map" || joined.contains("map") {
            action = "location";
            kind = "locations";
            confidence = 0.8;
        } else if folder == "magic items"
            || folder == "magic-items"
            || folder == "items"
            || joined.contains("magic item")
        {
            action = "kit";
            kind = "items";
            confidence = 0.8;
        } else if joined.contains("monster") || joined.contains("enemy") {
            action = "kit";
            kind = "enemies";
            confidence = 0.75;
        }
    } else if AUDIO_EXT.contains(&ext.as_str()) {
        action = "asset";
        kind = "audio";
        confidence = 0.85;
        if joined.contains("puzzle") || folder == "music" {
            action = "puzzle";
            kind = "puzzles";
            confidence = 0.7;
        }
    } else if DOC_EXT.contains(&ext.as_str()) || ext.is_empty() {
        if folder == "magic items"
            || folder == "magic-items"
            || folder == "items"
            || joined.contains("magic item")
        {
            action = "kit";
            kind = "items";
            confidence = 0.75;
        } else if joined.contains("variant")
            || joined.contains("species")
            || joined.contains("race")
        {
            action = "kit";
            kind = "species";
            confidence = 0.7;
        } else if joined.contains("spell") {
            action = "kit";
            kind = "spells";
            confidence = 0.7;
        } else if folder == "maps" || folder == "map" {
            action = "location";
            kind = "locations";
            confidence = 0.65;
        } else if joined.contains("letter") || joined.contains("handout") {
            action = "fact";
            kind = "facts";
            confidence = 0.7;
        } else if joined.contains("puzzle") {
            action = "puzzle";
            kind = "puzzles";
            confidence = 0.7;
        } else if ext == ".pdf" {
            action = "pdf";
            kind = "scenario";
            confidence = 0.9;
        } else {
            action = "doc";
            kind = "docs";
            confidence = 0.5;
        }
    } else if AUTHORED_EXT.contains(&ext.as_str()) {
        if folder == "magic items"
            || folder == "magic-items"
            || folder == "items"
            || joined.contains("magic item")
            || stem.eq_ignore_ascii_case("kit")
            || joined.contains("/kit.")
            || joined.starts_with("kit.")
        {
            action = "kit";
            kind = "items";
            confidence = 0.8;
        } else {
            action = "doc";
            kind = "docs";
            confidence = 0.75;
        }
    }

    if (folder == "artwork" || folder == "art" || folder == "images" || folder == "portraits")
        && IMAGE_EXT.contains(&ext.as_str())
    {
        action = "asset";
        kind = if folder.contains("portrait") {
            "portraits"
        } else {
            "art"
        };
        confidence = confidence.max(0.9);
    }

    let slug = {
        let from_stem = slug(&stem);
        if !from_stem.is_empty() {
            from_stem
        } else {
            let from_label = slug(&label_src);
            if from_label.is_empty() {
                "entry".into()
            } else {
                from_label
            }
        }
    };

    json!({
        "action": action,
        "kind": kind,
        "label": title_label(&label_src),
        "confidence": confidence,
        "slug": slug,
    })
}

fn queue_from_value(value: &Value) -> Result<Value, Vec<Diagnostic>> {
    let files = value
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            vec![diagnostic(
                "/files",
                "MISSING_FIELD",
                "missing files. List the pack paths this queue should classify. Nothing was imported.",
            )]
        })?;
    if files.is_empty() {
        return Err(vec![diagnostic(
            "/files",
            "EMPTY_PACK",
            "this pack is empty. Nothing was imported.",
        )]);
    }
    let mut diagnostics = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let rel = file_path(file, index);
        if let Some(problem) = path_problem(&rel, &format!("/files/{index}/path")) {
            diagnostics.push(problem);
        }
    }
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }

    let session = value
        .get("session")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let ruleset = value
        .get("ruleset")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut rows = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let rel = file_path(file, index);
        let mapped = classify(&rel);
        let slug = mapped["slug"].as_str().unwrap_or("entry");
        let mut row_id = format!("row-{}-{slug}", index + 1);
        if row_id.len() > 60 {
            row_id.truncate(60);
        }
        let confidence = mapped["confidence"].as_f64().unwrap_or(0.0);
        rows.push(json!({
            "id": row_id,
            "source": rel,
            "drive_id": file.get("id").cloned().unwrap_or(Value::Null),
            "local": file.get("local").cloned().unwrap_or(Value::Null),
            "action": mapped["action"],
            "kind": mapped["kind"],
            "label": mapped["label"],
            "slug": mapped["slug"],
            "confidence": mapped["confidence"],
            "selected": confidence >= 0.6,
            "payload": {},
            "issues": [],
            "status": "ready",
        }));
    }
    Ok(json!({
        "session": session,
        "ruleset": ruleset,
        "rows": rows,
        "ops": [],
        "kit": {"kinds": [], "tables": {}},
        "title": "",
        "scenario_id": "",
    }))
}

fn convert_value(value: &Value) -> Result<Value, Vec<Diagnostic>> {
    let files = value
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            vec![diagnostic(
                "/files",
                "MISSING_FIELD",
                "missing files. List the pack paths this conversion should read. Nothing was imported.",
            )]
        })?;
    if files.is_empty() {
        return Err(vec![diagnostic(
            "/files",
            "EMPTY_PACK",
            "this pack is empty. Nothing was imported.",
        )]);
    }

    let accepted = accepted_paths(value, files);
    let mut diagnostics = Vec::new();
    let mut scenario: Option<(String, Value)> = None;
    let mut kit: Option<(String, Value)> = None;
    let mut assets = Vec::new();
    let mut pdf_sources = Vec::new();
    let mut classified = Vec::new();

    for (index, file) in files.iter().enumerate() {
        let rel = file_path(file, index);
        let path = format!("/files/{index}/path");
        if let Some(problem) = path_problem(&rel, &path) {
            diagnostics.push(problem);
            continue;
        }
        if !accepted.contains(&rel) {
            continue;
        }
        let mapped = classify(&rel);
        classified.push(json!({
            "path": rel,
            "action": mapped["action"],
            "kind": mapped["kind"],
            "slug": mapped["slug"],
        }));
        let ext = file_ext(file_name(&rel));
        if !is_known_ext(&ext) {
            diagnostics.push(diagnostic(
                &path,
                "UNKNOWN_EXTENSION",
                format!(
                    "\"{rel}\" has an extension this pack converter cannot classify. Nothing was imported."
                ),
            ));
            continue;
        }
        if ext == ".pdf" {
            match pdf_extraction(file, &rel, &path) {
                Ok(extraction) => pdf_sources.push(json!({
                    "path": rel,
                    "action": "pdf",
                    "kind": mapped["kind"],
                    "extraction": extraction,
                })),
                Err(problem) => diagnostics.push(problem),
            }
            continue;
        }
        if IMAGE_EXT.contains(&ext.as_str()) || AUDIO_EXT.contains(&ext.as_str()) {
            assets.push(json!({
                "path": rel,
                "name": file_name(&rel),
                "action": mapped["action"],
                "kind": mapped["kind"],
            }));
            continue;
        }
        if AUTHORED_EXT.contains(&ext.as_str()) {
            let text = file.get("text").and_then(Value::as_str).unwrap_or("");
            match read_authored(&rel, text, &path) {
                Ok(Authored::Scenario(document)) => {
                    if let Some((other, _)) = &scenario {
                        diagnostics.push(diagnostic(
                            &path,
                            "DUPLICATE_SCENARIO",
                            format!(
                                "this pack already accepted authored scenario \"{other}\". Keep one scenario file. Nothing was imported."
                            ),
                        ));
                    } else {
                        scenario = Some((rel.clone(), document));
                    }
                }
                Ok(Authored::Kit(document)) => {
                    if let Some((other, _)) = &kit {
                        diagnostics.push(diagnostic(
                            &path,
                            "DUPLICATE_KIT",
                            format!(
                                "this pack already accepted authored kit \"{other}\". Keep one kit file. Nothing was imported."
                            ),
                        ));
                    } else {
                        kit = Some((rel.clone(), document));
                    }
                }
                Ok(Authored::Saved(document)) => {
                    if let Some((other, _)) = &scenario {
                        diagnostics.push(diagnostic(
                            &path,
                            "DUPLICATE_SCENARIO",
                            format!(
                                "this pack already accepted authored scenario \"{other}\". Keep one scenario file. Nothing was imported."
                            ),
                        ));
                    } else {
                        scenario = Some((rel.clone(), document));
                    }
                }
                Ok(Authored::Other) => {}
                Err(problems) => diagnostics.extend(problems),
            }
            continue;
        }
        if DOC_EXT.contains(&ext.as_str()) || ext.is_empty() {
            continue;
        }
    }

    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }

    if scenario.is_none() {
        let missing = if pdf_sources.is_empty() {
            "this pack has no authored scenario with a start place. Name the places the files already contain. Nothing was imported."
        } else {
            "this pack has a PDF source and no authored start place. PDF extraction can supply parsed structures later. Nothing was imported."
        };
        return Err(vec![diagnostic("/scenario", "MISSING_FIELD", missing)]);
    }

    let (scenario_path, scenario_doc) = scenario.expect("scenario");
    let credits = credits_of(&scenario_doc);
    let mut report = json!({
        "ok": true,
        "scenario": scenario_doc,
        "scenario_path": scenario_path,
        "assets": assets,
        "pdf_sources": pdf_sources,
        "classified": classified,
        "credits": credits,
    });
    if let Some((kit_path, kit_doc)) = kit {
        report["kit"] = kit_doc;
        report["kit_path"] = json!(kit_path);
    }
    Ok(report)
}

fn authored_scenario_from_request(value: &Value) -> Result<Value, Vec<Diagnostic>> {
    if let Some(document) = value.get("document") {
        return finish_scenario_file("", document.clone());
    }
    let path = value
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or("scenario.yaml");
    if let Some(problem) = path_problem(path, "/path") {
        return Err(vec![problem]);
    }
    let text = value.get("text").and_then(Value::as_str).unwrap_or("");
    match read_authored(path, text, "/path")? {
        Authored::Scenario(document) | Authored::Saved(document) => {
            finish_scenario_file(path, document)
        }
        Authored::Kit(_) => Err(vec![diagnostic(
            "/path",
            "UNSUPPORTED_FIELD",
            "this file is a kit, not a scenario. Nothing was imported.",
        )]),
        Authored::Other => Err(vec![diagnostic(
            "/path",
            "MISSING_FIELD",
            "this file has no authored start place. Nothing was imported.",
        )]),
    }
}

fn finish_scenario_file(path: &str, document: Value) -> Result<Value, Vec<Diagnostic>> {
    let start = document
        .get("starting_location")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if start.is_empty() && document.get("format").is_none() {
        return Err(vec![diagnostic(
            "/starting_location",
            "MISSING_FIELD",
            "missing starting_location. Name a place this file already contains. Nothing was imported.",
        )]);
    }
    let file = scenario_file_name(&document, Some(&json!(path))).unwrap_or_else(|| {
        if path.is_empty() {
            "scenario.yaml".into()
        } else {
            file_name(path).to_string()
        }
    });
    let yaml = serde_yaml::to_string(&document).unwrap_or_else(|_| document.to_string());
    Ok(json!({
        "ok": true,
        "document": document,
        "file": file,
        "yaml": yaml,
        "credits": credits_of(&document),
    }))
}

enum Authored {
    Scenario(Value),
    Kit(Value),
    Saved(Value),
    Other,
}

fn read_authored(rel: &str, text: &str, path: &str) -> Result<Authored, Vec<Diagnostic>> {
    let value = parse_authored(text).map_err(|mut diagnostics| {
        for item in &mut diagnostics {
            item.path = path.to_string();
            if !item.message.contains(rel) {
                item.message = format!("{rel}: {}", item.message);
            }
        }
        diagnostics
    })?;
    if !value.is_object() {
        return Err(vec![diagnostic(
            path,
            "INVALID_DOCUMENT",
            format!("\"{rel}\" must be a mapping. Nothing was imported."),
        )]);
    }
    if value.get("format").is_some() {
        let report: Value =
            serde_json::from_str(&crate::content::import_content(text)).expect("content report");
        if report.get("ok") == Some(&json!(true)) {
            return Ok(Authored::Saved(
                report.get("document").cloned().unwrap_or(value),
            ));
        }
        return Err(diagnostics_from_report(&report, path, rel));
    }
    if looks_like_kit(&value) && !looks_like_scenario(&value) {
        return Ok(Authored::Kit(value));
    }
    if looks_like_scenario(&value) {
        return keep_scenario(rel, text, path, value);
    }
    if looks_like_kit(&value) {
        return Ok(Authored::Kit(value));
    }
    Ok(Authored::Other)
}

fn keep_scenario(
    rel: &str,
    text: &str,
    path: &str,
    original: Value,
) -> Result<Authored, Vec<Diagnostic>> {
    let report: Value =
        serde_json::from_str(&crate::content::import_scenario(text)).expect("scenario report");
    if report.get("ok") == Some(&json!(true)) {
        return Ok(Authored::Scenario(
            report.get("document").cloned().unwrap_or(original),
        ));
    }
    let diagnostics = diagnostics_from_report(&report, path, rel);
    let only_unsupported = diagnostics
        .iter()
        .all(|item| item.code == "UNSUPPORTED_FIELD");
    if only_unsupported && authored_places_present(&original) {
        return Ok(Authored::Scenario(original));
    }
    if !authored_places_present(&original) {
        let mut out = diagnostics;
        if !out.iter().any(|item| item.code == "MISSING_FIELD") {
            out.push(diagnostic(
                path,
                "MISSING_FIELD",
                format!(
                    "\"{rel}\" has no authored start place. Name the places this file already contains. Nothing was imported."
                ),
            ));
        }
        return Err(out);
    }
    Err(diagnostics)
}

fn authored_places_present(document: &Value) -> bool {
    let start = document
        .get("starting_location")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if start.is_empty() {
        return false;
    }
    document
        .get("locations")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter().any(|row| {
                row.get("id")
                    .and_then(Value::as_str)
                    .map(|id| id == start)
                    .unwrap_or(false)
            })
        })
        .unwrap_or(false)
}

fn looks_like_scenario(value: &Value) -> bool {
    value.get("locations").is_some()
        || value.get("starting_location").is_some()
        || (value.get("id").is_some()
            && value.get("title").is_some()
            && value.get("ruleset").is_some())
}

fn looks_like_kit(value: &Value) -> bool {
    if value.get("kinds").is_some() || value.get("tables").is_some() {
        return true;
    }
    KIT_KINDS.iter().any(|kind| value.get(*kind).is_some())
}

fn parse_authored(text: &str) -> Result<Value, Vec<Diagnostic>> {
    let trimmed = text.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() {
        return Err(vec![diagnostic(
            "/",
            "EMPTY_DOCUMENT",
            "This file is empty. Nothing was imported.",
        )]);
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return serde_json::from_str(trimmed).map_err(|err| {
            vec![diagnostic(
                "/",
                "UNREADABLE",
                format!("could not read this file as JSON: {err} Nothing was imported."),
            )]
        });
    }
    let yaml: serde_yaml::Value = serde_yaml::from_str(trimmed).map_err(|err| {
        vec![diagnostic(
            "/",
            "UNREADABLE",
            format!("could not read this file as YAML: {err} Nothing was imported."),
        )]
    })?;
    serde_json::to_value(yaml).map_err(|err| {
        vec![diagnostic(
            "/",
            "UNREADABLE",
            format!("could not read this YAML as a document: {err} Nothing was imported."),
        )]
    })
}

fn accepted_paths(value: &Value, files: &[Value]) -> BTreeSet<String> {
    if let Some(rows) = value.get("accepted").and_then(Value::as_array) {
        return rows
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
    }
    files
        .iter()
        .enumerate()
        .map(|(index, file)| file_path(file, index))
        .collect()
}

fn credits_of(document: &Value) -> Value {
    let mut credits = Map::new();
    if let Some(credit) = document.get("credit") {
        return credit.clone();
    }
    for key in ["designer", "author", "publisher", "developer"] {
        if let Some(value) = document.get(key) {
            if value.as_str().map(|text| !text.is_empty()).unwrap_or(false) {
                credits.insert(key.to_string(), value.clone());
            }
        }
    }
    Value::Object(credits)
}

fn scenario_file_name(document: &Value, path: Option<&Value>) -> Option<String> {
    if let Some(path) = path.and_then(Value::as_str) {
        let name = file_name(path);
        if !name.is_empty() && is_safe_file_name(name) {
            return Some(name.to_string());
        }
    }
    document
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| is_safe_file_name(id))
        .map(|id| format!("{id}.yaml"))
}

fn is_safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && name != "."
        && name != ".."
        && !name.contains("..")
}

fn path_problem(rel: &str, path: &str) -> Option<Diagnostic> {
    let normalised = rel.replace('\\', "/");
    if normalised.is_empty() {
        return Some(diagnostic(
            path,
            "UNSAFE_PATH",
            "a pack path is empty. Nothing was imported.",
        ));
    }
    if normalised.starts_with('/') || normalised.contains(':') {
        return Some(diagnostic(
            path,
            "UNSAFE_PATH",
            format!("\"{rel}\" is not a relative pack path. Nothing was imported."),
        ));
    }
    for part in normalised.split('/') {
        if part == ".." {
            return Some(diagnostic(
                path,
                "UNSAFE_PATH",
                format!("\"{rel}\" leaves the pack folder. Nothing was imported."),
            ));
        }
    }
    None
}

fn is_known_ext(ext: &str) -> bool {
    ext.is_empty()
        || IMAGE_EXT.contains(&ext)
        || AUDIO_EXT.contains(&ext)
        || DOC_EXT.contains(&ext)
        || AUTHORED_EXT.contains(&ext)
}

fn pdf_extraction(file: &Value, rel: &str, path: &str) -> Result<Value, Diagnostic> {
    let local = file
        .get("local")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if local.is_empty() {
        return Ok(Value::Null);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let report: Value =
            serde_json::from_str(&crate::pdf::extract_pdf(local)).map_err(|err| {
                diagnostic(
                    path,
                    "UNREADABLE",
                    format!("\"{rel}\" could not be extracted ({err}). Nothing was imported."),
                )
            })?;
        if report.get("ok") == Some(&json!(true)) {
            return Ok(report);
        }
        let first = report
            .get("diagnostics")
            .and_then(Value::as_array)
            .and_then(|rows| rows.first())
            .cloned()
            .unwrap_or(json!({}));
        let code = first
            .get("code")
            .and_then(Value::as_str)
            .unwrap_or("UNREADABLE");
        let message = first
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("this PDF could not be extracted. Nothing was imported.");
        Err(diagnostic(path, leak_code(code), message.to_string()))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (rel, path);
        Ok(Value::Null)
    }
}

fn file_path(file: &Value, index: usize) -> String {
    file.get("path")
        .or_else(|| file.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("file-{index}"))
}

fn file_name(rel: &str) -> &str {
    rel.rsplit(['/', '\\']).next().unwrap_or(rel)
}

fn file_stem(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_string(),
        _ => name.to_string(),
    }
}

fn file_ext(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => {
            format!(".{}", ext.to_lowercase())
        }
        _ => String::new(),
    }
}

fn slug(value: &str) -> String {
    let mut out = String::new();
    let mut hyphen = false;
    for ch in value.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            out.push(lower);
            hyphen = false;
        } else if !out.is_empty() && !hyphen {
            out.push('-');
            hyphen = true;
        }
    }
    let trimmed = out.trim_matches('-');
    trimmed.chars().take(40).collect()
}

fn title_label(label: &str) -> String {
    if label != label.to_lowercase() {
        return label.to_string();
    }
    let mut out = String::new();
    let mut start = true;
    for ch in label.chars() {
        if ch.is_alphanumeric() {
            if start {
                out.extend(ch.to_uppercase());
                start = false;
            } else {
                out.extend(ch.to_lowercase());
            }
        } else {
            out.push(ch);
            start = true;
        }
    }
    out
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

fn diagnostics_from_report(report: &Value, path: &str, rel: &str) -> Vec<Diagnostic> {
    report
        .get("diagnostics")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| Diagnostic {
                    path: path.to_string(),
                    code: leak_code(
                        row.get("code")
                            .and_then(Value::as_str)
                            .unwrap_or("UNREADABLE"),
                    ),
                    message: format!(
                        "{rel}: {}",
                        row.get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("this file was not imported.")
                    ),
                })
                .collect()
        })
        .unwrap_or_else(|| {
            vec![diagnostic(
                path,
                "UNREADABLE",
                format!("\"{rel}\" was not imported."),
            )]
        })
}

fn leak_code(code: &str) -> &'static str {
    match code {
        "EMPTY_DOCUMENT" => "EMPTY_DOCUMENT",
        "UNREADABLE" => "UNREADABLE",
        "INVALID_DOCUMENT" => "INVALID_DOCUMENT",
        "UNKNOWN_FORMAT" => "UNKNOWN_FORMAT",
        "UNSUPPORTED_FIELD" => "UNSUPPORTED_FIELD",
        "MISSING_FIELD" => "MISSING_FIELD",
        "UNKNOWN_REFERENCE" => "UNKNOWN_REFERENCE",
        "DUPLICATE_ASSET" => "DUPLICATE_ASSET",
        "UNSAFE_ASSET" => "UNSAFE_ASSET",
        "UNSUPPORTED_ASSET" => "UNSUPPORTED_ASSET",
        "UNSUPPORTED_ENCODING" => "UNSUPPORTED_ENCODING",
        "MISSING_FILE" => "MISSING_FILE",
        "NOT_PDF" => "NOT_PDF",
        "TRUNCATED" => "TRUNCATED",
        "ENCRYPTED" => "ENCRYPTED",
        "EMPTY_EXTRACT" => "EMPTY_EXTRACT",
        _ => "UNREADABLE",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classified(path: &str) -> Value {
        serde_json::from_str(&classify_path(path)).unwrap()
    }

    fn converted(request: Value) -> Value {
        serde_json::from_str(&convert_pack(&request.to_string())).unwrap()
    }

    fn queued(request: Value) -> Value {
        serde_json::from_str(&build_queue_from_listing(&request.to_string())).unwrap()
    }

    fn scenario_yaml() -> &'static str {
        "id: bell\ntitle: Bell\nruleset: table-rules\nstarting_location: square\ndesigner: Mira Holt\nlocations:\n  - id: square\n    name: Square\n    exits: []\n"
    }

    #[test]
    fn classify_matches_pack_heuristics() {
        let cases = [
            ("Artwork/hero.png", "asset", "art"),
            ("Maps/Castle.png", "location", "locations"),
            ("Magic Items/sword.pdf", "kit", "items"),
            ("Magic Items/loot_cleaver.jpg", "kit", "items"),
            ("SpeciesVariants/wolfkin.md", "kit", "species"),
            ("Music Puzzle/theme.ogg", "puzzle", "puzzles"),
            ("Letters/handout.txt", "fact", "facts"),
            ("armyofthedamned.pdf", "pdf", "scenario"),
        ];
        for (path, action, kind) in cases {
            let mapped = classified(path);
            assert_eq!(mapped["action"], action, "{path}");
            assert_eq!(mapped["kind"], kind, "{path}");
        }
    }

    #[test]
    fn queue_selects_confident_rows() {
        let queue = queued(json!({
            "session": "s1",
            "ruleset": "table-rules",
            "files": [
                {"path": "Artwork/a.png", "id": "1", "name": "a.png"},
                {"path": "notes.tmp", "id": "2", "name": "notes.tmp"},
            ]
        }));
        assert_eq!(queue["ok"], Value::Null);
        assert_eq!(queue["rows"].as_array().unwrap().len(), 2);
        assert_eq!(queue["rows"][0]["selected"], true);
        assert_eq!(queue["rows"][0]["action"], "asset");
        assert_eq!(queue["rows"][1]["selected"], false);
        assert_eq!(queue["ruleset"], "table-rules");
    }

    #[test]
    fn authored_files_convert_without_inventing_places() {
        let report = converted(json!({
            "files": [
                {"path": "keep.yaml", "text": scenario_yaml()},
                {"path": "kit.yaml", "text": "items:\n  lantern:\n    id: lantern\n    name: Lantern\n"},
                {"path": "Artwork/hero.png"},
                {"path": "adventure.pdf"},
            ]
        }));
        assert_eq!(report["ok"], true, "{report}");
        assert_eq!(report["scenario"]["id"], "bell");
        assert_eq!(report["scenario"]["starting_location"], "square");
        assert_eq!(report["scenario"]["designer"], "Mira Holt");
        assert_eq!(report["credits"]["designer"], "Mira Holt");
        assert_eq!(report["kit"]["items"]["lantern"]["name"], "Lantern");
        assert_eq!(report["assets"][0]["name"], "hero.png");
        assert_eq!(report["pdf_sources"][0]["path"], "adventure.pdf");
        assert_eq!(report["pdf_sources"][0]["extraction"], Value::Null);
        assert!(report["scenario"]["locations"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["id"] != "start" && row["id"] != "hub"));
    }

    #[test]
    fn empty_pack_is_refused() {
        let report = converted(json!({"files": []}));
        assert_eq!(report["ok"], false);
        assert_eq!(report["diagnostics"][0]["code"], "EMPTY_PACK");
        assert!(report.get("scenario").is_none());
    }

    #[test]
    fn path_escape_is_refused() {
        let report = converted(json!({
            "files": [
                {"path": "../secret.yaml", "text": scenario_yaml()},
            ]
        }));
        assert_eq!(report["ok"], false);
        assert_eq!(report["diagnostics"][0]["code"], "UNSAFE_PATH");
        assert!(report["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("Nothing was imported"));
    }

    #[test]
    fn malformed_yaml_is_refused() {
        let report = converted(json!({
            "files": [
                {"path": "keep.yaml", "text": ":\n  - ["},
            ]
        }));
        assert_eq!(report["ok"], false);
        assert_eq!(report["diagnostics"][0]["code"], "UNREADABLE");
        assert!(report.get("scenario").is_none());
    }

    #[test]
    fn unknown_extension_is_refused() {
        let report = converted(json!({
            "files": [
                {"path": "keep.yaml", "text": scenario_yaml()},
                {"path": "notes.tmp"},
            ]
        }));
        assert_eq!(report["ok"], false);
        assert_eq!(report["diagnostics"][0]["code"], "UNKNOWN_EXTENSION");
    }

    #[test]
    fn missing_start_place_is_refused() {
        let report = converted(json!({
            "files": [
                {"path": "keep.yaml", "text": "id: bell\ntitle: Bell\nruleset: table-rules\nlocations: []\n"},
            ]
        }));
        assert_eq!(report["ok"], false);
        assert!(report["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["code"] == "MISSING_FIELD"));
        assert!(report.get("scenario").is_none());
    }

    #[test]
    fn pdf_only_pack_does_not_invent_a_scenario() {
        let report = converted(json!({
            "files": [{"path": "adventure.pdf"}]
        }));
        assert_eq!(report["ok"], false);
        assert_eq!(report["diagnostics"][0]["code"], "MISSING_FIELD");
        let message = report["diagnostics"][0]["message"].as_str().unwrap();
        assert!(message.contains("PDF"), "{message}");
    }

    #[test]
    fn local_pdf_extraction_keeps_printed_text_without_inventing_a_place() {
        let dir = std::env::temp_dir().join("enedi-pack-pdf");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ferry.pdf");
        write_simple_pdf(&path, "Lantern Ferry\nReed Scout");
        let report = converted(json!({
            "files": [
                {"path": "keep.yaml", "text": scenario_yaml()},
                {"path": "ferry.pdf", "local": path.to_str().unwrap()},
            ]
        }));
        assert_eq!(report["ok"], true, "{report}");
        assert_eq!(report["scenario"]["starting_location"], "square");
        let extraction = &report["pdf_sources"][0]["extraction"];
        assert_eq!(extraction["ok"], true, "{extraction}");
        assert!(
            extraction["text"]
                .as_str()
                .unwrap()
                .contains("Lantern Ferry"),
            "{extraction}"
        );
        assert!(report["scenario"]["locations"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["id"] != "start" && row["name"] != "Lantern Ferry"));
    }

    fn write_simple_pdf(path: &std::path::Path, text: &str) {
        let stream = format!("BT\n/F1 12 Tf\n54 740 Td\n({text}) Tj\nET\n");
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
            format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = vec![0usize];
        for (i, obj) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n{obj}\nendobj\n", i + 1).as_bytes());
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets.iter().skip(1) {
            out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn commit_keeps_the_original_scenario_file_name() {
        let report: Value = serde_json::from_str(&commit_authored(
            &json!({
                "files": [{"path": "Bell Keep.yaml", "text": scenario_yaml()}]
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(report["ok"], true, "{report}");
        assert_eq!(report["scenario_file"], "Bell Keep.yaml");
        assert_eq!(report["scenario"]["id"], "bell");
    }

    #[test]
    fn create_scenario_file_refuses_a_stub() {
        let report: Value = serde_json::from_str(&create_scenario_file(
            &json!({
                "path": "blank.yaml",
                "text": "id: blank\ntitle: Blank\nruleset: table-rules\n"
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(report["ok"], false);
        assert_eq!(report["diagnostics"][0]["code"], "MISSING_FIELD");
    }
}
