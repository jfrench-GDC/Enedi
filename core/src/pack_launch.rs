//! Studio pack scan, commit, and blank-scenario create.
//!
//! Scan lists a local folder, classifies each path, and builds a review queue.
//! Commit writes a scenario only when the Rust reader accepts it. A refusal
//! removes the scenario and the shelves this commit copied. A blank create
//! writes the same stub the pack path starts from.

use crate::pack::{classify_path, extract_pdf_text};
use crate::pack_harvest::{
    body_harvest_to_ops, guess_title, handout_markers, harvest_adventure_body, import_warnings,
    kit_from_pdf_text, looks_like_sentence, note_unplaced, pdf_fault, setup_from_pdf_text, slug,
    title_from_stem,
};
use crate::scenario_file::{self, asset_folder, Expect, Source, SHELVES};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const STUB_START: &str = "start";
const STUB_HUB: &str = "hub";
const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];
const AUDIO_EXT: &[&str] = &["ogg", "mp3", "wav", "m4a", "aac", "flac", "webm"];
const DOC_EXT: &[&str] = &["pdf", "txt", "md", "html", "docx"];
const BUILTIN_KINDS: &[&str] = &["items", "npcs", "enemies", "puzzles", "tokens"];

pub fn create_scenario(
    scenarios_dir: &str,
    scenario_id: &str,
    title: &str,
    ruleset: &str,
    rulesets_dir: &str,
) -> String {
    match create_scenario_inner(
        Path::new(scenarios_dir),
        scenario_id,
        title,
        ruleset,
        Path::new(rulesets_dir),
    ) {
        Ok(path) => json!({
            "ok": true,
            "path": path,
            "file": Path::new(&path).file_name().and_then(|name| name.to_str()).unwrap_or(""),
            "id": Path::new(&path).file_stem().and_then(|name| name.to_str()).unwrap_or(""),
        })
        .to_string(),
        Err(message) => json!({"ok": false, "issues": [message]}).to_string(),
    }
}

pub fn scan_pack(request: &str) -> String {
    match scan_pack_inner(request) {
        Ok(report) => report.to_string(),
        Err(message) => json!({"ok": false, "issues": [message]}).to_string(),
    }
}

pub fn save_queue(request: &str) -> String {
    match save_queue_inner(request) {
        Ok(report) => report.to_string(),
        Err(message) => json!({"ok": false, "issues": [message]}).to_string(),
    }
}

pub fn commit_pack(request: &str) -> String {
    match commit_pack_inner(request) {
        Ok(report) => report.to_string(),
        Err(message) => json!({"ok": false, "issues": [message]}).to_string(),
    }
}

fn create_scenario_inner(
    scenarios_dir: &Path,
    scenario_id: &str,
    title: &str,
    ruleset: &str,
    rulesets_dir: &Path,
) -> Result<String, String> {
    if ruleset.trim().is_empty() {
        return Err("Choose a ruleset first.".into());
    }
    fs::create_dir_all(scenarios_dir).map_err(|err| err.to_string())?;
    let mut sid = slug(scenario_id);
    if sid.is_empty() {
        sid = "imported-pack".into();
    }
    let sid = scenario_file::free_name(scenarios_dir, &sid);
    let path = scenarios_dir.join(format!("{sid}.yaml"));
    let title = if title.trim().is_empty() {
        sid.clone()
    } else {
        title.to_string()
    };
    let doc = minimal_document(ruleset, &sid, &title, rulesets_dir);
    write_accepted_scenario(&path, &doc)?;
    Ok(path.to_string_lossy().into_owned())
}

fn scan_pack_inner(request: &str) -> Result<Value, String> {
    let body: Value = serde_json::from_str(request).map_err(|err| err.to_string())?;
    let staging = required_path(&body, "staging_root")?;
    prune_staging(&staging);
    let session = new_session_id();
    let stage = staging.join(&session);
    fs::create_dir_all(&stage).map_err(|err| err.to_string())?;
    let ruleset = body["ruleset"]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "Choose a ruleset first.".to_string())?
        .to_string();
    let rulesets_dir = body["rulesets_dir"].as_str().unwrap_or("").to_string();
    let local_path = body["local_path"].as_str().unwrap_or("").trim().to_string();
    if local_path.is_empty() {
        return Err("Paste a folder or PDF path first.".into());
    }
    let files = list_local_folder(&expand_home(&local_path))?;
    let mut staged = Vec::new();
    for mut file in files {
        let src = PathBuf::from(file["local"].as_str().unwrap_or(""));
        let rel = file["path"].as_str().unwrap_or("file").to_string();
        let dest = stage.join(&rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        if src.is_file() && !dest.exists() {
            fs::copy(&src, &dest).map_err(|err| err.to_string())?;
        }
        file["local"] = json!(dest.to_string_lossy());
        staged.push(file);
    }
    let mut queue = build_queue_from_listing(&staged, &session, &ruleset);
    enrich_queue(
        &mut queue,
        &stage,
        body["provider"].as_str().unwrap_or("scripted"),
        Path::new(&rulesets_dir),
    );
    fs::write(
        stage.join("queue.json"),
        serde_json::to_string_pretty(&queue).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())?;
    fs::write(
        stage.join("meta.json"),
        serde_json::to_string_pretty(&json!({
            "session": session,
            "ruleset": ruleset,
            "local_path": local_path,
        }))
        .map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())?;
    Ok(json!({
        "ok": true,
        "session": session,
        "stage": stage.to_string_lossy(),
        "queue": queue,
    }))
}

fn save_queue_inner(request: &str) -> Result<Value, String> {
    let body: Value = serde_json::from_str(request).map_err(|err| err.to_string())?;
    let staging = required_path(&body, "staging_root")?;
    let session = body["session"].as_str().unwrap_or("").to_string();
    if session.is_empty() {
        return Err("Unknown pack session.".into());
    }
    let mut queue = body
        .get("queue")
        .cloned()
        .ok_or_else(|| "queue mapping required".to_string())?;
    let stage = staging.join(&session);
    fs::create_dir_all(&stage).map_err(|err| err.to_string())?;
    if body["rebuild_ops"].as_bool() == Some(true) {
        let rulesets_dir = body["rulesets_dir"].as_str().unwrap_or("");
        rebuild_ops(&mut queue, Path::new(rulesets_dir));
    }
    fs::write(
        stage.join("queue.json"),
        serde_json::to_string_pretty(&queue).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())?;
    Ok(json!({"ok": true, "queue": queue}))
}

fn commit_pack_inner(request: &str) -> Result<Value, String> {
    let body: Value = serde_json::from_str(request).map_err(|err| err.to_string())?;
    let staging = required_path(&body, "staging_root")?;
    let scenarios_dir = required_path(&body, "scenarios_dir")?;
    let rulesets_dir = body["rulesets_dir"].as_str().unwrap_or("").to_string();
    let session = body["session"].as_str().unwrap_or("").to_string();
    let stage = staging.join(&session);
    let mut queue = if body.get("queue").is_some_and(Value::is_object) {
        body["queue"].clone()
    } else {
        load_queue(&stage)?
    };
    let ruleset = queue["ruleset"]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "Choose a ruleset first.".to_string())?
        .to_string();
    let title = queue["title"]
        .as_str()
        .filter(|value| !value.is_empty())
        .unwrap_or("Imported Pack")
        .to_string();
    let mut scenario_id = queue["scenario_id"]
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let candidate = slug(&title);
            if candidate.is_empty() {
                "imported-pack".into()
            } else {
                candidate
            }
        });
    let mut ops = queue["ops"].as_array().cloned().unwrap_or_default();
    ops.retain(|op| !(op["op"] == "set" && matches!(op["path"].as_str(), Some("id" | "party"))));
    let deselected: Vec<String> = queue["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["selected"] != true && row["action"] == "location")
        .filter_map(|row| row["slug"].as_str().map(str::to_string))
        .collect();
    ops.retain(|op| {
        !(op["op"] == "upsert"
            && op["collection"] == "locations"
            && op["id"]
                .as_str()
                .is_some_and(|id| deselected.iter().any(|skip| skip == id)))
    });

    let preview_doc = apply_ops(
        &minimal_document(&ruleset, &scenario_id, &title, Path::new(&rulesets_dir)),
        &ops,
    )?;
    if let Err(issues) = accept_document(&preview_doc) {
        return Ok(json!({
            "ok": false,
            "issues": issues,
            "scenario_id": scenario_id,
        }));
    }

    let created = create_scenario_inner(
        &scenarios_dir,
        &scenario_id,
        &title,
        &ruleset,
        Path::new(&rulesets_dir),
    )?;
    let path = PathBuf::from(&created);
    scenario_id = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(&scenario_id)
        .to_string();

    let written = (|| -> Result<Value, Vec<String>> {
        let current = read_yaml(&path).map_err(|err| vec![err])?;
        let merged = apply_ops(&current, &ops).map_err(|err| vec![err])?;
        write_accepted_scenario(&path, &merged).map_err(|err| vec![err])?;
        let copied = copy_accepted_assets(&mut queue, &stage, &path).map_err(|err| vec![err])?;
        bind_assets(&path, &queue).map_err(|err| vec![err])?;
        let text = fs::read_to_string(&path).map_err(|err| vec![err.to_string()])?;
        let report: Value = serde_json::from_str(&crate::content::import_scenario(&text))
            .unwrap_or_else(|_| json!({"ok": false}));
        if report["ok"] != true {
            return Err(diagnostics_of(&report));
        }
        Ok(json!(copied))
    })();

    let written = written.and_then(|assets| {
        if rulesets_dir.is_empty() {
            return Ok((assets, json!({"ok": true, "skipped": true, "kinds": []})));
        }
        let kit = upsert_kit(&queue, &ruleset, Path::new(&rulesets_dir));
        match kit["error"].as_str().filter(|_| brings_kit(&queue)) {
            Some(error) => Err(vec![format!(
                "The kit could not be saved, so nothing was imported: {error}"
            )]),
            None => Ok((assets, kit)),
        }
    });

    match written {
        Ok((assets, kit)) => {
            let warnings = read_yaml(&path)
                .map(|document| import_warnings(&queue, &document))
                .unwrap_or_default();
            let _ = fs::write(
                stage.join("queue.json"),
                serde_json::to_string_pretty(&queue).unwrap_or_else(|_| "{}".into()),
            );
            let _ = fs::write(stage.join("committed"), b"");
            Ok(json!({
                "ok": true,
                "path": path.to_string_lossy(),
                "file": path.file_name().and_then(|name| name.to_str()).unwrap_or(""),
                "scenario_id": scenario_id,
                "title": title,
                "assets": assets,
                "kit": kit,
                "warnings": warnings,
            }))
        }
        Err(issues) => {
            discard_written_scenario(&path);
            Ok(json!({
                "ok": false,
                "issues": issues,
                "path": path.to_string_lossy(),
                "scenario_id": scenario_id,
            }))
        }
    }
}

/// How much of one PDF a scan reads.
const PDF_CHARS: usize = 120_000;

fn enrich_queue(queue: &mut Value, stage: &Path, provider: &str, rulesets_dir: &Path) {
    let ruleset = queue["ruleset"].as_str().unwrap_or("").to_string();
    let mut pdf_texts = Vec::new();
    let mut title_hint = queue["title"].as_str().unwrap_or("").to_string();
    if let Some(rows) = queue["rows"].as_array_mut() {
        for (at, row) in rows.iter_mut().enumerate() {
            if row["action"] != "pdf" {
                continue;
            }
            let local = row["local"].as_str().unwrap_or("").to_string();
            let path = PathBuf::from(&local);
            if !path.is_file() {
                row["status"] = json!("needs_fix");
                row["issues"] = json!(["PDF could not be staged."]);
                continue;
            }
            let extracted: Value =
                serde_json::from_str(&extract_pdf_text(&local, PDF_CHARS)).unwrap_or(json!({}));
            let text = extracted["text"].as_str().unwrap_or("").to_string();
            if text.trim().is_empty() {
                row["status"] = json!("needs_fix");
                row["issues"] = json!([pdf_fault(&extracted)]);
                row["selected"] = json!(false);
                continue;
            }
            pdf_texts.push((at, text.clone()));
            let from_file =
                title_from_stem(path.file_stem().and_then(|s| s.to_str()).unwrap_or(""));
            let guessed = guess_title(&text);
            let pick =
                if !guessed.is_empty() && !looks_like_sentence(&guessed) && guessed.len() <= 48 {
                    guessed
                } else if !from_file.is_empty() {
                    from_file
                } else {
                    row["label"].as_str().unwrap_or("").to_string()
                };
            if title_hint.is_empty() {
                title_hint = pick;
            }
            row["payload"] = json!({"chars": text.len(), "path": local});
            row["status"] = json!("parsed");
        }
    }
    if title_hint.is_empty() {
        title_hint = queue["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["selected"] == true)
            .and_then(|row| row["label"].as_str())
            .unwrap_or("Imported Pack")
            .to_string();
    }
    let joined = pdf_texts
        .iter()
        .map(|(_, text)| text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let setup = if pdf_texts.is_empty() {
        String::new()
    } else {
        setup_from_pdf_text(&joined, &title_hint)
    };
    let (mut ops, mut kit) = heuristic_ops_from_queue(queue, &title_hint, &setup);
    queue["ai_issues"] = json!(["heuristic scaffold"]);
    if !provider.is_empty() && provider != "scripted" && provider != "offline" {
        let issues = queue["ai_issues"].as_array().cloned().unwrap_or_default();
        let mut issues = issues;
        issues.push(json!(
            "A model was requested. This scan kept the heuristic scaffold. Pack authoring still works without a model."
        ));
        queue["ai_issues"] = json!(issues);
    }
    if !pdf_texts.is_empty() {
        let appendix = kit_from_pdf_text(&joined);
        kit = merge_kit(&kit, &appendix);
        let harvest = harvest_adventure_body(&joined, &appendix["enemies"], &title_hint);
        let body_ops = body_harvest_to_ops(&harvest);
        if !body_ops.is_empty() {
            ops.retain(|op| {
                !(op["op"] == "upsert"
                    && op["collection"] == "locations"
                    && matches!(op["id"].as_str(), Some("start" | "hub")))
            });
            ops = merge_ops(ops, body_ops);
        }
        if let Some(loot) = harvest["items"].as_object() {
            if !loot.is_empty() {
                kit = merge_kit(
                    &kit,
                    &json!({"kinds": [], "tables": {"items": loot}, "items": loot}),
                );
            }
        }
        add_harvest_rows(queue, &appendix, &harvest);
        for marker in handout_markers(&joined) {
            add_row_if_missing(
                queue,
                json!({
                    "id": format!("appendix-marker-{}", marker["id"].as_str().unwrap_or("handout")),
                    "drive_id": "",
                    "source": "pdf-appendix",
                    "label": marker["name"],
                    "slug": marker["id"],
                    "action": if marker["kind"] == "maps" { "location" } else { "fact" },
                    "kind": if marker["kind"] == "maps" { "locations" } else { "facts" },
                    "selected": true,
                    "status": "parsed",
                    "issues": ["Image-only page — bind art manually if needed."],
                    "payload": {},
                    "local": "",
                }),
            );
        }
        if !setup.is_empty() {
            ops.retain(|op| !(op["op"] == "set" && op["path"] == "setup"));
            ops.insert(0, json!({"op": "set", "path": "setup", "value": setup}));
        }
        if let Some(npcs) = appendix["npcs"].as_object() {
            for (nid, npc) in npcs {
                ops.push(json!({
                    "op": "upsert",
                    "collection": "npcs",
                    "id": nid,
                    "value": {
                        "id": nid,
                        "name": npc["name"],
                        "text": npc["notes"].as_str().unwrap_or(""),
                    },
                }));
            }
        }
        let enemy_count = appendix["enemies"]
            .as_object()
            .map(|m| m.len())
            .unwrap_or(0);
        let place_count = harvest["locations"]
            .as_array()
            .map(|rows| rows.len())
            .unwrap_or(0);
        let enc_count = harvest["encounters"]
            .as_array()
            .map(|rows| rows.len())
            .unwrap_or(0);
        let obj_count = harvest["objectives"]
            .as_array()
            .map(|rows| rows.len())
            .unwrap_or(0);
        queue["ai_issues"] = json!([
            "heuristic scaffold",
            format!("appendix harvest: {enemy_count} enemies"),
            format!("body harvest: {place_count} places, {enc_count} encounters, {obj_count} objectives"),
        ]);
        let _ = stage;
    }
    queue["ops"] = json!(ops);
    queue["kit"] = kit;
    queue["title"] = json!(title_hint);
    let scenario_id = {
        let candidate = slug(queue["title"].as_str().unwrap_or(""));
        if candidate.is_empty() {
            "imported-pack".to_string()
        } else {
            candidate
        }
    };
    queue["scenario_id"] = json!(scenario_id);
    let preview = apply_ops(
        &minimal_document(
            &ruleset,
            queue["scenario_id"].as_str().unwrap_or("imported-pack"),
            queue["title"].as_str().unwrap_or("Imported Pack"),
            rulesets_dir,
        ),
        queue["ops"].as_array().unwrap_or(&Vec::new()),
    );
    if let Ok(document) = &preview {
        note_unplaced(queue, &pdf_texts, PDF_CHARS, document);
    }
    store_preview(queue, preview);
}

fn rebuild_ops(queue: &mut Value, rulesets_dir: &Path) {
    let title = queue["title"]
        .as_str()
        .unwrap_or("Imported Pack")
        .to_string();
    let setup = if queue["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|row| row["action"] == "pdf")
    {
        format!("Imported adventure: {title}")
    } else {
        String::new()
    };
    let (mut ops, kit) = heuristic_ops_from_queue(queue, &title, &setup);
    let existing: Vec<Value> = queue["ops"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|op| {
            op["op"] == "set"
                && matches!(
                    op["path"].as_str(),
                    Some("title" | "setup" | "voice" | "description" | "ruleset")
                )
        })
        .cloned()
        .collect();
    if !existing.is_empty() {
        ops = merge_ops(ops, existing);
    }
    queue["ops"] = json!(ops);
    queue["kit"] = kit;
    let ruleset = queue["ruleset"].as_str().unwrap_or("").to_string();
    let preview = apply_ops(
        &minimal_document(
            &ruleset,
            queue["scenario_id"].as_str().unwrap_or("imported-pack"),
            queue["title"].as_str().unwrap_or("Imported Pack"),
            rulesets_dir,
        ),
        queue["ops"].as_array().unwrap_or(&Vec::new()),
    );
    store_preview(queue, preview);
}

fn store_preview(queue: &mut Value, preview: Result<Value, String>) {
    let issues = match preview {
        Ok(doc) => accept_document(&doc).err().unwrap_or_default(),
        Err(err) => vec![err],
    };
    queue["validation_ok"] = json!(issues.is_empty());
    queue["validation_issues"] = json!(issues);
}

fn heuristic_ops_from_queue(
    queue: &Value,
    title_hint: &str,
    setup_hint: &str,
) -> (Vec<Value>, Value) {
    let ruleset = queue["ruleset"].as_str().unwrap_or("");
    let title = if title_hint.is_empty() {
        "Imported Pack"
    } else {
        title_hint
    };
    let (mut ops, mut kit) = scripted_ops(setup_hint, ruleset, title);
    let location_rows: Vec<Value> = queue["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["selected"] == true && row["action"] == "location")
        .cloned()
        .collect();
    if !location_rows.is_empty() {
        ops.retain(|op| !(op["op"] == "upsert" && op["collection"] == "locations"));
        ops.retain(|op| !(op["op"] == "set" && op["path"] == "starting_location"));
        ops.push(json!({"op": "remove", "collection": "locations", "id": STUB_START}));
        ops.push(json!({"op": "remove", "collection": "locations", "id": STUB_HUB}));
        let ids: Vec<String> = location_rows
            .iter()
            .enumerate()
            .map(|(i, row)| {
                row["slug"]
                    .as_str()
                    .filter(|value| !value.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("place-{i}"))
            })
            .collect();
        ops.push(json!({"op": "set", "path": "starting_location", "value": ids[0]}));
        for (index, row) in location_rows.iter().enumerate() {
            let mut exits = Vec::new();
            if index > 0 {
                exits.push(ids[index - 1].clone());
            }
            if index + 1 < ids.len() {
                exits.push(ids[index + 1].clone());
            }
            ops.push(json!({
                "op": "upsert",
                "collection": "locations",
                "id": ids[index],
                "value": {
                    "id": ids[index],
                    "name": row["label"].as_str().unwrap_or(&ids[index]),
                    "text": format!("Mapped place from {}.", row["source"].as_str().unwrap_or("")),
                    "exits": exits,
                    "features": [],
                },
            }));
        }
    }
    for row in queue["rows"].as_array().into_iter().flatten() {
        if row["selected"] != true {
            continue;
        }
        if row["action"] == "fact" {
            let fid = row["slug"].as_str().unwrap_or("fact");
            ops.push(json!({
                "op": "upsert",
                "collection": "facts",
                "id": fid,
                "value": {
                    "id": fid,
                    "kind": "gm_secret",
                    "text": format!("Handout from {}: {}.", row["source"].as_str().unwrap_or(""), row["label"].as_str().unwrap_or("")),
                },
            }));
        }
        if row["action"] == "puzzle" {
            let pid = row["slug"].as_str().unwrap_or("puzzle");
            ops.push(json!({
                "op": "upsert",
                "collection": "facts",
                "id": format!("{pid}-hook"),
                "value": {
                    "id": format!("{pid}-hook"),
                    "kind": "gm_secret",
                    "text": format!("Puzzle material from {} ({}).", row["source"].as_str().unwrap_or(""), row["label"].as_str().unwrap_or("")),
                },
            }));
            ops.push(json!({
                "op": "upsert",
                "collection": "objectives",
                "id": format!("solve-{pid}"),
                "value": {
                    "id": format!("solve-{pid}"),
                    "name": format!("Solve {}", row["label"].as_str().unwrap_or(pid)),
                    "text": format!("Work the puzzle from {}.", row["source"].as_str().unwrap_or("")),
                },
            }));
        }
        if row["action"] == "kit" && row["kind"] == "npcs" {
            let nid = row["slug"].as_str().unwrap_or("npc");
            ops.push(json!({
                "op": "upsert",
                "collection": "npcs",
                "id": nid,
                "value": {
                    "id": nid,
                    "name": row["label"].as_str().unwrap_or(nid),
                    "text": format!("Imported from {}.", row["source"].as_str().unwrap_or("")),
                },
            }));
        }
        if row["action"] == "asset" && row["kind"] == "portraits" {
            let nid = row["slug"].as_str().unwrap_or("npc");
            ops.push(json!({
                "op": "upsert",
                "collection": "npcs",
                "id": nid,
                "value": {
                    "id": nid,
                    "name": row["label"].as_str().unwrap_or(nid),
                    "text": format!("Portrait from {}.", row["source"].as_str().unwrap_or("")),
                    "portrait": "",
                },
            }));
        }
    }
    kit = merge_kit_from_queue(&kit, queue);
    (ops, kit)
}

fn scripted_ops(text: &str, ruleset: &str, title: &str) -> (Vec<Value>, Value) {
    let setup = {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            format!("Imported adventure: {title}")
        } else {
            trimmed.chars().take(500).collect()
        }
    };
    let ops = vec![
        json!({"op": "set", "path": "title", "value": title}),
        json!({"op": "set", "path": "ruleset", "value": ruleset}),
        json!({"op": "set", "path": "voice", "value": "Clear table voice, paced for reading aloud."}),
        json!({"op": "set", "path": "setup", "value": setup}),
        json!({"op": "set", "path": "description", "value": format!("Imported from a content pack ({title}).")}),
        json!({"op": "set", "path": "starting_location", "value": STUB_START}),
        json!({
            "op": "upsert",
            "collection": "locations",
            "id": STUB_START,
            "value": {
                "id": STUB_START,
                "name": "Starting Place",
                "text": "The pack's threshold. Further places wait beyond.",
                "exits": [STUB_HUB],
                "features": [],
            },
        }),
        json!({
            "op": "upsert",
            "collection": "locations",
            "id": STUB_HUB,
            "value": {
                "id": STUB_HUB,
                "name": "Crossroads",
                "text": "A junction drawn from the imported material.",
                "exits": [STUB_START],
                "features": [],
            },
        }),
    ];
    (ops, json!({"kinds": [], "tables": {}}))
}

fn apply_ops(current: &Value, ops: &[Value]) -> Result<Value, String> {
    let mut doc = current.clone();
    if !doc.is_object() {
        return Err("document must be a mapping".into());
    }
    for (index, op) in ops.iter().enumerate() {
        let kind = op["op"].as_str().unwrap_or("").to_lowercase();
        match kind.as_str() {
            "set" => {
                let path = op["path"].as_str().unwrap_or("");
                if ![
                    "title",
                    "description",
                    "setup",
                    "voice",
                    "starting_location",
                    "ending_location",
                    "journal",
                    "ruleset",
                    "designer",
                    "author",
                    "publisher",
                    "developer",
                    "built_in",
                ]
                .contains(&path)
                {
                    return Err(format!("op {index}: set path {path:?} is not allowed"));
                }
                doc[path] = op.get("value").cloned().unwrap_or(Value::Null);
            }
            "upsert" | "patch" | "remove" => {
                let collection = op["collection"].as_str().unwrap_or("");
                if ![
                    "locations",
                    "items",
                    "npcs",
                    "facts",
                    "objectives",
                    "encounters",
                ]
                .contains(&collection)
                {
                    return Err(format!(
                        "op {index}: collection {collection:?} is not allowed"
                    ));
                }
                let id = op["id"]
                    .as_str()
                    .ok_or_else(|| format!("op {index}: {kind} requires a string id"))?;
                let rows = doc
                    .as_object_mut()
                    .unwrap()
                    .entry(collection.to_string())
                    .or_insert_with(|| json!([]));
                let list = rows
                    .as_array_mut()
                    .ok_or_else(|| format!("{collection} must be a list"))?;
                let found = list.iter().position(|row| row["id"] == id);
                match kind.as_str() {
                    "remove" => {
                        if let Some(at) = found {
                            list.remove(at);
                        }
                    }
                    "upsert" => {
                        let mut value = op
                            .get("value")
                            .cloned()
                            .filter(Value::is_object)
                            .ok_or_else(|| {
                                format!("op {index}: upsert requires a mapping value")
                            })?;
                        value["id"] = json!(id);
                        if let Some(at) = found {
                            list[at] = value;
                        } else {
                            list.push(value);
                        }
                    }
                    _ => {
                        let fields = op
                            .get("fields")
                            .cloned()
                            .filter(Value::is_object)
                            .ok_or_else(|| {
                                format!("op {index}: patch requires a mapping fields")
                            })?;
                        let at = found.ok_or_else(|| {
                            format!("op {index}: no {collection} row with id {id:?}")
                        })?;
                        if let Some(object) = list[at].as_object_mut() {
                            if let Some(extra) = fields.as_object() {
                                for (key, value) in extra {
                                    object.insert(key.clone(), value.clone());
                                }
                            }
                            object.insert("id".into(), json!(id));
                        }
                    }
                }
            }
            other => return Err(format!("op {index}: unknown op {other:?}")),
        }
    }
    Ok(doc)
}

fn accept_document(doc: &Value) -> Result<Value, Vec<String>> {
    let text = serde_json::to_string(doc).map_err(|err| vec![err.to_string()])?;
    let report: Value = serde_json::from_str(&crate::content::import_scenario(&text))
        .map_err(|err| vec![err.to_string()])?;
    if report["ok"] == true {
        Ok(report["document"].clone())
    } else {
        Err(diagnostics_of(&report))
    }
}

fn write_accepted_scenario(path: &Path, doc: &Value) -> Result<(), String> {
    let accepted = accept_document(doc).map_err(|issues| issues.join("; "))?;
    let yaml = crate::yaml_out::to_string(&accepted)?;
    let before = scenario_file::read(path).ok().map(|now| now.revision());
    let expect = before.as_deref().map_or(Expect::New, Expect::Revision);
    scenario_file::write(path, &Source::new(yaml), expect).map(|_| ())
}

fn discard_written_scenario(path: &Path) {
    let _ = fs::remove_file(path);
    for kind in SHELVES {
        let shelf = asset_folder(path, kind);
        if shelf.is_dir() {
            let _ = fs::remove_dir_all(shelf);
        }
    }
}

fn copy_accepted_assets(
    queue: &mut Value,
    stage: &Path,
    scenario_path: &Path,
) -> Result<Vec<String>, String> {
    let mut copied = Vec::new();
    let file_name = scenario_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("scenario.yaml")
        .to_string();
    let Some(rows) = queue["rows"].as_array_mut() else {
        return Ok(copied);
    };
    for row in rows {
        if row["selected"] != true {
            continue;
        }
        let action = row["action"].as_str().unwrap_or("");
        let kind = row["kind"].as_str().unwrap_or("");
        if !["asset", "location", "puzzle", "kit", "fact", "doc", "pdf"].contains(&action) {
            continue;
        }
        let Some(src) = local_file(row, stage) else {
            continue;
        };
        let ext = src
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut shelf = "art";
        if action == "location" && IMAGE_EXT.contains(&ext.as_str()) {
            shelf = "locations";
        } else if kind == "portraits" && IMAGE_EXT.contains(&ext.as_str()) {
            shelf = "portraits";
        } else if (action == "fact" || action == "doc")
            && (DOC_EXT.contains(&ext.as_str()) || IMAGE_EXT.contains(&ext.as_str()))
        {
            shelf = "docs";
        } else if AUDIO_EXT.contains(&ext.as_str()) {
            shelf = "audio";
        } else if !IMAGE_EXT.contains(&ext.as_str())
            && !AUDIO_EXT.contains(&ext.as_str())
            && !DOC_EXT.contains(&ext.as_str())
        {
            continue;
        } else if action == "pdf" {
            shelf = "docs";
        }
        let dest_dir = asset_folder(scenario_path, shelf);
        fs::create_dir_all(&dest_dir).map_err(|err| err.to_string())?;
        let dest_name = if (action == "location" || kind == "portraits")
            && IMAGE_EXT.contains(&ext.as_str())
        {
            format!(
                "{}.{}",
                row["slug"]
                    .as_str()
                    .unwrap_or_else(|| src.file_stem().and_then(|s| s.to_str()).unwrap_or("file")),
                ext
            )
        } else {
            src.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("file")
                .to_string()
        };
        let dest = dest_dir.join(&dest_name);
        fs::copy(&src, &dest).map_err(|err| err.to_string())?;
        copied.push(dest.to_string_lossy().into_owned());
        let reference = format!("{file_name}|{dest_name}");
        let mut payload = row.get("payload").cloned().unwrap_or(json!({}));
        if IMAGE_EXT.contains(&ext.as_str()) {
            payload["art"] = json!(reference);
        }
        payload["file"] = json!(reference);
        payload["shelf"] = json!(shelf);
        row["payload"] = payload;
        if shelf == "locations" && IMAGE_EXT.contains(&ext.as_str()) {
            let art_dir = asset_folder(scenario_path, "art");
            fs::create_dir_all(&art_dir).map_err(|err| err.to_string())?;
            let mirror = art_dir.join(&dest_name);
            if !mirror.exists() {
                fs::copy(&src, &mirror).map_err(|err| err.to_string())?;
                copied.push(mirror.to_string_lossy().into_owned());
            }
        }
    }
    Ok(copied)
}

fn bind_assets(scenario_path: &Path, queue: &Value) -> Result<(), String> {
    let mut doc = read_yaml(scenario_path)?;
    let mut cover = doc["art"].as_str().unwrap_or("").to_string();
    for row in queue["rows"].as_array().into_iter().flatten() {
        if row["selected"] != true {
            continue;
        }
        let reference = row["payload"]["art"]
            .as_str()
            .or_else(|| row["payload"]["file"].as_str())
            .unwrap_or("")
            .to_string();
        if reference.is_empty() {
            continue;
        }
        let action = row["action"].as_str().unwrap_or("");
        let kind = row["kind"].as_str().unwrap_or("");
        let slug = row["slug"].as_str().unwrap_or("");
        if action == "location" {
            if let Some(locations) = doc["locations"].as_array_mut() {
                for place in locations {
                    if place["id"] == slug {
                        place["art"] = json!(reference);
                        if cover.is_empty() {
                            cover = reference.clone();
                        }
                    }
                }
            }
        } else if kind == "portraits" || (action == "kit" && kind == "npcs") {
            if let Some(npcs) = doc["npcs"].as_array_mut() {
                for person in npcs {
                    if person["id"] == slug {
                        person["portrait"] = json!(reference);
                    }
                }
            }
        } else if action == "asset" && (kind == "art" || kind == "portraits") && cover.is_empty() {
            cover = reference;
        }
    }
    if !cover.is_empty() {
        doc["art"] = json!(cover);
    }
    write_accepted_scenario(scenario_path, &doc)
}

/// Whether this pack has rules entries the ruleset must hold.
fn brings_kit(queue: &Value) -> bool {
    let drafted = queue["kit"]["tables"]
        .as_object()
        .into_iter()
        .flatten()
        .any(|(_, table)| table.as_object().is_some_and(|rows| !rows.is_empty()));
    drafted
        || queue["rows"].as_array().into_iter().flatten().any(|row| {
            row["selected"] == true && row["action"] == "kit" && row["payload"]["encounter"] != true
        })
}

fn upsert_kit(queue: &Value, ruleset: &str, rulesets_dir: &Path) -> Value {
    let path = rulesets_dir.join(format!("{ruleset}.json"));
    if !path.is_file() {
        return json!({"ok": false, "error": format!("ruleset {ruleset} not found")});
    }
    let Ok(text) = fs::read_to_string(&path) else {
        return json!({"ok": false, "error": format!("could not read ruleset {ruleset}")});
    };
    let Ok(mut profile) = serde_json::from_str::<Value>(&text) else {
        return json!({"ok": false, "error": format!("ruleset {ruleset} is not JSON")});
    };
    let original_kit = profile.get("kit").cloned().unwrap_or(json!({}));
    let mut kit = original_kit.clone();
    let draft = queue.get("kit").cloned().unwrap_or(json!({}));
    if let Some(tables) = draft["tables"].as_object() {
        for (kind, table) in tables {
            if let Some(entries) = table.as_object() {
                if kit.get("tables").is_none() {
                    kit["tables"] = json!({});
                }
                if kit["tables"].get(kind).is_none() {
                    kit["tables"][kind] = json!({});
                }
                for (id, entry) in entries {
                    kit["tables"][kind][id] = entry.clone();
                    if BUILTIN_KINDS.contains(&kind.as_str()) {
                        kit[kind][id] = entry.clone();
                    }
                }
            }
        }
    }
    for row in queue["rows"].as_array().into_iter().flatten() {
        if row["selected"] != true || row["action"] != "kit" {
            continue;
        }
        if row["payload"]["encounter"] == true {
            continue;
        }
        let kind = row["kind"].as_str().unwrap_or("items");
        let id = row["slug"].as_str().unwrap_or("entry");
        if kit["tables"][kind].get(id).is_some() {
            continue;
        }
        let entry = json!({
            "id": id,
            "name": row["label"].as_str().unwrap_or(id),
            "notes": format!("Imported from {}", row["source"].as_str().unwrap_or("")),
            "summary": format!("Imported from {}", row["source"].as_str().unwrap_or("")),
        });
        if kit.get("tables").is_none() {
            kit["tables"] = json!({});
        }
        if kit["tables"].get(kind).is_none() {
            kit["tables"][kind] = json!({});
        }
        kit["tables"][kind][id] = entry.clone();
        if BUILTIN_KINDS.contains(&kind) {
            kit[kind][id] = entry;
        }
    }
    let kinds = kit["tables"]
        .as_object()
        .map(|m| m.keys().cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    if kit == original_kit {
        return json!({"ok": true, "skipped": true, "kinds": kinds});
    }
    profile["kit"] = kit;
    let part = rulesets_dir.join(format!("{ruleset}.json.part"));
    let saved = fs::write(
        &part,
        serde_json::to_string_pretty(&profile).unwrap_or(text),
    )
    .and_then(|()| fs::rename(&part, &path));
    if saved.is_err() {
        let _ = fs::remove_file(&part);
        return json!({"ok": false, "error": format!("could not write ruleset {ruleset}")});
    }
    json!({"ok": true, "kinds": kinds})
}

pub(crate) fn expand_home(path: &str) -> PathBuf {
    if path == "~" {
        return home_dir();
    }
    if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        return home_dir().join(rest);
    }
    PathBuf::from(path)
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn list_local_folder(root: &Path) -> Result<Vec<Value>, String> {
    let root = expand_home(&root.to_string_lossy());
    let root = root.canonicalize().unwrap_or(root);
    if root.is_file() {
        return Ok(vec![json!({
            "id": root.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
            "name": root.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
            "path": root.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
            "mime": "",
            "size": root.metadata().map(|m| m.len()).unwrap_or(0),
            "local": root.to_string_lossy(),
        })]);
    }
    if !root.is_dir() {
        return Err(format!("Not a folder or file: {}", root.display()));
    }
    let mut out = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        let entries = fs::read_dir(&dir).map_err(|err| err.to_string())?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if !path.is_file() {
                continue;
            }
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".enedi-part"))
            {
                continue;
            }
            let rel = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push(json!({
                "id": rel,
                "name": path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
                "path": rel,
                "mime": "",
                "size": path.metadata().map(|m| m.len()).unwrap_or(0),
                "local": path.to_string_lossy(),
            }));
        }
    }
    out.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    Ok(out)
}

fn build_queue_from_listing(files: &[Value], session: &str, ruleset: &str) -> Value {
    let mut rows = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let rel = file["path"]
            .as_str()
            .or_else(|| file["name"].as_str())
            .unwrap_or("file");
        let mapped: Value = serde_json::from_str(&classify_path(rel)).unwrap_or(json!({}));
        let stem = Path::new(rel)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(rel);
        let slug = {
            let candidate = slug(stem);
            if candidate.is_empty() {
                slug(mapped["label"].as_str().unwrap_or("entry"))
            } else {
                candidate
            }
        };
        let slug = if slug.is_empty() {
            "entry".into()
        } else {
            slug
        };
        let label = mapped["label"].as_str().unwrap_or(stem);
        let label = if label == label.to_lowercase() {
            title_from_stem(label)
        } else {
            label.to_string()
        };
        let confidence = mapped["confidence"].as_f64().unwrap_or(0.55);
        let row_id = format!("row-{}-{}", index + 1, slug);
        rows.push(json!({
            "id": row_id.chars().take(60).collect::<String>(),
            "source": rel,
            "drive_id": file.get("id").cloned().unwrap_or(json!("")),
            "local": file.get("local").cloned().unwrap_or(json!("")),
            "action": mapped["action"],
            "kind": mapped["kind"],
            "label": label,
            "slug": slug,
            "confidence": confidence,
            "selected": confidence >= 0.6,
            "payload": {},
            "issues": [],
            "status": "ready",
        }));
    }
    json!({
        "session": session,
        "ruleset": ruleset,
        "rows": rows,
        "ops": [],
        "kit": {"kinds": [], "tables": {}},
        "title": "",
        "scenario_id": "",
    })
}

fn add_harvest_rows(queue: &mut Value, appendix: &Value, harvest: &Value) {
    if let Some(enemies) = appendix["enemies"].as_object() {
        for (eid, enemy) in enemies {
            add_row_if_missing(
                queue,
                json!({
                    "id": format!("appendix-enemy-{eid}"),
                    "drive_id": "",
                    "source": "pdf-appendix",
                    "label": enemy["name"],
                    "slug": eid,
                    "action": "kit",
                    "kind": "enemies",
                    "selected": true,
                    "status": "parsed",
                    "issues": [],
                    "payload": {
                        "hp": enemy["hp"],
                        "ac": enemy["ac"],
                        "to_hit": enemy["to_hit"],
                        "damage": enemy["damage"],
                    },
                    "local": "",
                }),
            );
        }
    }
    for loc in harvest["locations"].as_array().into_iter().flatten() {
        add_row_if_missing(
            queue,
            json!({
                "id": format!("body-place-{}", loc["id"].as_str().unwrap_or("place")),
                "drive_id": "",
                "source": "pdf-body",
                "label": loc["name"],
                "slug": loc["id"],
                "action": "location",
                "kind": "locations",
                "selected": true,
                "status": "parsed",
                "issues": [],
                "payload": {},
                "local": "",
            }),
        );
    }
}

fn add_row_if_missing(queue: &mut Value, row: Value) {
    let slug = row["slug"].as_str().unwrap_or("").to_string();
    let exists = queue["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|existing| existing["slug"] == slug);
    if !exists {
        if let Some(rows) = queue["rows"].as_array_mut() {
            rows.push(row);
        }
    }
}

fn merge_ops(base: Vec<Value>, overlay: Vec<Value>) -> Vec<Value> {
    let mut out = base;
    for op in overlay {
        if op["op"] == "set" {
            if let Some(existing) = out
                .iter_mut()
                .find(|row| row["op"] == "set" && row["path"] == op["path"])
            {
                *existing = op;
                continue;
            }
        } else if matches!(op["op"].as_str(), Some("upsert" | "remove")) {
            if let Some(existing) = out.iter_mut().find(|row| {
                row["op"] == op["op"]
                    && row["collection"] == op["collection"]
                    && row["id"] == op["id"]
            }) {
                *existing = op;
                continue;
            }
        }
        out.push(op);
    }
    out
}

fn merge_kit(base: &Value, overlay: &Value) -> Value {
    let mut merged = base.clone();
    for key in ["enemies", "npcs", "items"] {
        if let Some(table) = overlay.get(key).and_then(Value::as_object) {
            if merged.get(key).is_none() {
                merged[key] = json!({});
            }
            for (id, entry) in table {
                merged[key][id] = entry.clone();
            }
        }
    }
    if let Some(tables) = overlay["tables"].as_object() {
        if merged.get("tables").is_none() {
            merged["tables"] = json!({});
        }
        for (kind, table) in tables {
            if let Some(entries) = table.as_object() {
                if merged["tables"].get(kind).is_none() {
                    merged["tables"][kind] = json!({});
                }
                for (id, entry) in entries {
                    merged["tables"][kind][id] = entry.clone();
                }
            }
        }
    }
    merged
}

fn merge_kit_from_queue(kit: &Value, queue: &Value) -> Value {
    let mut merged = kit.clone();
    if merged.get("tables").is_none() {
        merged["tables"] = json!({});
    }
    for row in queue["rows"].as_array().into_iter().flatten() {
        if row["selected"] != true || row["action"] != "kit" {
            continue;
        }
        if row["payload"]["encounter"] == true {
            continue;
        }
        let kind = row["kind"].as_str().unwrap_or("items");
        let id = row["slug"].as_str().unwrap_or("entry");
        if merged["tables"].get(kind).is_none() {
            merged["tables"][kind] = json!({});
        }
        merged["tables"][kind][id] = json!({
            "id": id,
            "name": row["label"].as_str().unwrap_or(id),
            "summary": format!("Imported from {}", row["source"].as_str().unwrap_or("")),
            "notes": format!("Imported from {}", row["source"].as_str().unwrap_or("")),
        });
    }
    merged
}

fn authored_starter_party(ruleset: &str, rulesets_dir: &Path) -> Value {
    let plain = json!([{"id": "pc", "name": "Adventurer", "kind": "pc"}]);
    if ruleset.trim().is_empty() || rulesets_dir.as_os_str().is_empty() {
        return plain;
    }
    for path in [
        rulesets_dir.join(format!("{ruleset}.json")),
        rulesets_dir
            .join("starters")
            .join(format!("{ruleset}.json")),
    ] {
        if let Some(party) = read_starter_party(&path) {
            return party;
        }
    }
    plain
}

fn read_starter_party(path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    let profile: Value = serde_json::from_str(&text).ok()?;
    let rows = profile.get("starter_party")?.as_array()?;
    let party: Vec<Value> = rows
        .iter()
        .filter(|row| {
            row.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty())
        })
        .cloned()
        .collect();
    if party.is_empty() {
        None
    } else {
        Some(Value::Array(party))
    }
}

fn minimal_document(ruleset: &str, scenario_id: &str, title: &str, rulesets_dir: &Path) -> Value {
    let party = authored_starter_party(ruleset, rulesets_dir);
    json!({
        "id": scenario_id,
        "title": if title.is_empty() { scenario_id } else { title },
        "ruleset": ruleset,
        "setup": "Opening.",
        "starting_location": STUB_START,
        "locations": [
            {"id": STUB_START, "name": "Starting Place", "exits": [], "features": []},
        ],
        "party": party,
        "npcs": [],
        "items": [],
        "facts": [],
        "encounters": [],
        "objectives": [],
        "reactions": [],
    })
}

fn prune_staging(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let committed = path.join("committed").exists();
        let mut newest = path.metadata().and_then(|meta| meta.modified()).ok();
        if let Ok(files) = fs::read_dir(&path) {
            for file in files.flatten() {
                if file.path().extension().and_then(|ext| ext.to_str()) != Some("json") {
                    continue;
                }
                if let Ok(modified) = file.metadata().and_then(|meta| meta.modified()) {
                    newest = Some(newest.map_or(modified, |current| current.max(modified)));
                }
            }
        }
        let stale = newest
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age.as_secs() > 2 * 24 * 3600);
        if committed || stale {
            let _ = fs::remove_dir_all(path);
        }
    }
}

fn load_queue(stage: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(stage.join("queue.json"))
        .map_err(|_| format!("Unknown pack session {}", stage.display()))?;
    serde_json::from_str(&text).map_err(|err| err.to_string())
}

fn read_yaml(path: &Path) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|err| err.to_string())?;
    serde_yaml::from_str(&text).map_err(|err| err.to_string())
}

fn local_file(row: &Value, stage: &Path) -> Option<PathBuf> {
    if let Some(local) = row["local"].as_str() {
        let path = PathBuf::from(local);
        if path.is_file() {
            return Some(path);
        }
    }
    let rel = row["source"]
        .as_str()
        .or_else(|| row["name"].as_str())
        .unwrap_or("");
    let dest = stage.join(rel);
    dest.is_file().then_some(dest)
}

fn required_path(body: &Value, key: &str) -> Result<PathBuf, String> {
    let value = body[key].as_str().unwrap_or("").trim();
    if value.is_empty() {
        Err(format!("{key} is required"))
    } else {
        Ok(PathBuf::from(value))
    }
}

fn diagnostics_of(report: &Value) -> Vec<String> {
    report["diagnostics"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            format!(
                "{}: {}",
                row["path"].as_str().unwrap_or("/"),
                row["message"]
                    .as_str()
                    .or_else(|| row["code"].as_str())
                    .unwrap_or("refused")
            )
        })
        .collect()
}

fn new_session_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}").chars().rev().take(12).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("enedi-pack-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn create_scenario_writes_yaml_the_reader_accepts() {
        let dir = scratch("create");
        let report: Value = serde_json::from_str(&create_scenario(
            dir.to_str().unwrap(),
            "pack-smoke",
            "Pack Smoke",
            "pack-rules",
            "",
        ))
        .unwrap();
        assert_eq!(report["ok"], true, "{report}");
        let path = dir.join("pack-smoke.yaml");
        let text = fs::read_to_string(&path).unwrap();
        let imported: Value =
            serde_json::from_str(&crate::content::import_scenario(&text)).unwrap();
        assert_eq!(imported["ok"], true, "{imported}");
        assert_eq!(imported["document"]["title"], "Pack Smoke");
        assert_eq!(
            imported["document"]["party"],
            json!([{"id": "pc", "name": "Adventurer", "kind": "pc"}])
        );
        let again: Value = serde_json::from_str(&create_scenario(
            dir.to_str().unwrap(),
            "pack-smoke",
            "Pack Smoke",
            "pack-rules",
            "",
        ))
        .unwrap();
        assert_ne!(again["file"], report["file"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn renamed_ruleset_reads_the_authored_starter_party() {
        let root = scratch("starter-party");
        let scenarios = root.join("scenarios");
        let rulesets = root.join("rulesets");
        fs::create_dir_all(&scenarios).unwrap();
        fs::create_dir_all(&rulesets).unwrap();
        fs::write(
            rulesets.join("veil-copy.json"),
            r#"{"id":"veil-copy","starter_party":[{"id":"pc","name":"Scout","kind":"pc","hp":9,"sanity":8,"dice":[{"id":"lead","faces":[{},{}]}]}]}"#,
        )
        .unwrap();
        let report: Value = serde_json::from_str(&create_scenario(
            scenarios.to_str().unwrap(),
            "renamed-blank",
            "Renamed Blank",
            "veil-copy",
            rulesets.to_str().unwrap(),
        ))
        .unwrap();
        assert_eq!(report["ok"], true, "{report}");
        let text = fs::read_to_string(scenarios.join("renamed-blank.yaml")).unwrap();
        let imported: Value =
            serde_json::from_str(&crate::content::import_scenario(&text)).unwrap();
        assert_eq!(imported["ok"], true, "{imported}");
        assert_eq!(imported["document"]["party"][0]["hp"], 9);
        assert_eq!(imported["document"]["party"][0]["sanity"], 8);
        assert_eq!(imported["document"]["party"][0]["dice"][0]["id"], "lead");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_and_commit_keep_a_mapped_place_and_its_art() {
        let root = scratch("scan-commit");
        let pack = root.join("pack");
        fs::create_dir_all(pack.join("Artwork")).unwrap();
        fs::create_dir_all(pack.join("Maps")).unwrap();
        fs::write(
            pack.join("Artwork").join("banner.png"),
            b"\x89PNG\r\n\x1a\n",
        )
        .unwrap();
        fs::write(pack.join("Maps").join("keep.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        fs::write(pack.join("brief.txt"), "Lantern Ferry\nA cold wind.").unwrap();
        let scenarios = root.join("scenarios");
        fs::create_dir_all(&scenarios).unwrap();
        let staging = root.join("pack-import");
        fs::create_dir_all(&staging).unwrap();
        let scanned: Value = serde_json::from_str(&scan_pack(
            &json!({
                "staging_root": staging,
                "local_path": pack,
                "ruleset": "pack-rules",
                "provider": "scripted",
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(scanned["ok"], true, "{scanned}");
        assert!(scanned["queue"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["action"] == "location"));
        let committed: Value = serde_json::from_str(&commit_pack(
            &json!({
                "staging_root": staging,
                "scenarios_dir": scenarios,
                "session": scanned["session"],
                "queue": scanned["queue"],
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(committed["ok"], true, "{committed}");
        let path = PathBuf::from(committed["path"].as_str().unwrap());
        let text = fs::read_to_string(&path).unwrap();
        let imported: Value =
            serde_json::from_str(&crate::content::import_scenario(&text)).unwrap();
        assert_eq!(imported["ok"], true, "{imported}");
        assert!(!imported["document"]["locations"]
            .as_array()
            .unwrap()
            .is_empty());
        let stem = path.file_stem().unwrap().to_str().unwrap();
        let art = scenarios.join(format!("{stem}.art"));
        let locations = scenarios.join(format!("{stem}.locations"));
        assert!(art.is_dir() || locations.is_dir());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn requirement_28_an_import_names_the_pdf_text_it_left_out() {
        let root = scratch("left-out");
        let pack = root.join("pack");
        let scenarios = root.join("scenarios");
        fs::create_dir_all(&pack).unwrap();
        fs::create_dir_all(&scenarios).unwrap();
        let nave = "Rows of broken pews face a cracked altar under a fallen beam.";
        fs::write(
            pack.join("chapel.pdf"),
            crate::pack::tests::pdf_of(&[
                "Drowned Chapel",
                "The Nave",
                nave,
                "The Crypt",
                "Cold water covers the steps and something moves below it.",
            ]),
        )
        .unwrap();
        let mut damaged = crate::pack::tests::pdf_of(&["Lost"]);
        damaged.truncate(60);
        fs::write(pack.join("damaged.pdf"), damaged).unwrap();
        let folders = json!({
            "local_path": pack,
            "ruleset": "pack-rules",
            "staging_root": root.join("pack-import"),
            "scenarios_dir": scenarios,
            "rulesets_dir": "",
            "provider": "scripted",
        });
        let scanned: Value = serde_json::from_str(&scan_pack(&folders.to_string())).unwrap();
        assert_eq!(scanned["ok"], true, "{scanned}");
        let issue = |file: &str| {
            scanned["queue"]["rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["source"] == file)
                .unwrap()["issues"][0]
                .as_str()
                .unwrap()
                .to_string()
        };
        assert!(
            issue("chapel.pdf").contains("The Crypt Cold water"),
            "{scanned}"
        );
        assert!(issue("damaged.pdf").starts_with("The PDF could not be read:"));

        let mut commit = folders;
        commit["session"] = scanned["session"].clone();
        commit["queue"] = scanned["queue"].clone();
        let committed: Value = serde_json::from_str(&commit_pack(&commit.to_string())).unwrap();
        assert_eq!(committed["ok"], true, "{committed}");
        let warnings = committed["warnings"].to_string();
        assert!(warnings.contains("chapel.pdf: ") && warnings.contains("The Crypt Cold water"));
        assert!(warnings.contains("Starting Place"), "{warnings}");
        assert!(!warnings.contains("Rows of broken pews"), "{warnings}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_refused_commit_leaves_no_scenario_or_shelf() {
        let root = scratch("refuse");
        let scenarios = root.join("scenarios");
        fs::create_dir_all(&scenarios).unwrap();
        let staging = root.join("pack-import");
        let session = "refuse01";
        let stage = staging.join(session);
        fs::create_dir_all(&stage).unwrap();
        fs::write(stage.join("keep.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        let queue = json!({
            "session": session,
            "ruleset": "pack-rules",
            "title": "Broken Pack",
            "scenario_id": "broken-pack",
            "ops": [
                {"op": "set", "path": "starting_location", "value": "start"},
                {"op": "upsert", "collection": "locations", "id": "start", "value": {
                    "id": "start", "name": "Start", "exits": [], "features": []
                }},
                {"op": "upsert", "collection": "locations", "id": "far", "value": {
                    "id": "far", "name": "Far", "exits": ["nowhere"], "features": []
                }},
            ],
            "rows": [{
                "id": "row-1-keep",
                "source": "keep.png",
                "local": stage.join("keep.png"),
                "action": "location",
                "kind": "locations",
                "slug": "keep",
                "label": "Keep",
                "selected": true,
            }],
        });
        fs::write(stage.join("queue.json"), queue.to_string()).unwrap();
        let committed: Value = serde_json::from_str(&commit_pack(
            &json!({
                "staging_root": staging,
                "scenarios_dir": scenarios,
                "session": session,
                "queue": queue,
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(committed["ok"], false, "{committed}");
        assert!(!scenarios.join("broken-pack.yaml").exists());
        assert!(!scenarios.join("broken-pack.art").exists());
        assert!(!scenarios.join("broken-pack.locations").exists());
        let leftovers: Vec<_> = fs::read_dir(&scenarios)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_commit_that_fails_after_writing_discards_the_scenario_and_shelves() {
        let root = scratch("refuse-after-write");
        let scenarios = root.join("scenarios");
        fs::create_dir_all(&scenarios).unwrap();
        let staging = root.join("pack-import");
        let session = "refuse02";
        let stage = staging.join(session);
        fs::create_dir_all(&stage).unwrap();
        fs::write(stage.join("keep.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        fs::write(scenarios.join("broken-pack.locations"), b"not a shelf").unwrap();
        let queue = json!({
            "session": session,
            "ruleset": "pack-rules",
            "title": "Broken Pack",
            "scenario_id": "broken-pack",
            "ops": [
                {"op": "set", "path": "starting_location", "value": "start"},
                {"op": "upsert", "collection": "locations", "id": "start", "value": {
                    "id": "start", "name": "Start", "exits": [], "features": []
                }},
            ],
            "rows": [{
                "id": "row-1-keep",
                "source": "keep.png",
                "local": stage.join("keep.png"),
                "action": "location",
                "kind": "locations",
                "slug": "start",
                "label": "Start",
                "selected": true,
            }],
        });
        fs::write(stage.join("queue.json"), queue.to_string()).unwrap();
        let committed: Value = serde_json::from_str(&commit_pack(
            &json!({
                "staging_root": staging,
                "scenarios_dir": scenarios,
                "session": session,
                "queue": queue,
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(committed["ok"], false, "{committed}");
        assert!(!scenarios.join("broken-pack.yaml").exists());
        assert!(!scenarios.join("broken-pack.art").exists());
        assert!(!scenarios.join("broken-pack.locations").is_dir());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rebuild_keeps_the_harvested_setup() {
        let root = scratch("rebuild-setup");
        let staging = root.join("pack-import");
        let session = "rebuild1";
        fs::create_dir_all(staging.join(session)).unwrap();
        let saved: Value = serde_json::from_str(&save_queue(
            &json!({
                "staging_root": staging,
                "session": session,
                "rebuild_ops": true,
                "queue": {
                    "session": session,
                    "ruleset": "pack-rules",
                    "title": "Lantern Ferry",
                    "scenario_id": "lantern-ferry",
                    "ops": [
                        {"op": "set", "path": "setup", "value": "A cold wind over the ferry."},
                        {"op": "set", "path": "title", "value": "Lantern Ferry"}
                    ],
                    "rows": [{"id": "pdf-1", "action": "pdf", "selected": true, "payload": {"chars": 12}}]
                }
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(saved["ok"], true, "{saved}");
        let setup = saved["queue"]["ops"]
            .as_array()
            .unwrap()
            .iter()
            .find(|op| op["op"] == "set" && op["path"] == "setup")
            .unwrap();
        assert_eq!(setup["value"], "A cold wind over the ferry.");
        assert!(saved["queue"]["validation_issues"].is_array());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn commit_keeps_harvested_kit_stats_and_skips_an_empty_rewrite() {
        let root = scratch("kit-keep");
        let scenarios = root.join("scenarios");
        let rulesets = root.join("rulesets");
        fs::create_dir_all(&scenarios).unwrap();
        fs::create_dir_all(&rulesets).unwrap();
        let ruleset_path = rulesets.join("pack-rules.json");
        fs::write(
            &ruleset_path,
            r#"{"id":"pack-rules","kit":{"tables":{"enemies":{}}}}"#,
        )
        .unwrap();
        let before = fs::read_to_string(&ruleset_path).unwrap();
        let staging = root.join("pack-import");
        let session = "kitkeep";
        let stage = staging.join(session);
        fs::create_dir_all(&stage).unwrap();
        let queue = json!({
            "session": session,
            "ruleset": "pack-rules",
            "title": "Keep Stats",
            "scenario_id": "keep-stats",
            "ops": [
                {"op": "set", "path": "starting_location", "value": "start"},
                {"op": "upsert", "collection": "locations", "id": "start", "value": {
                    "id": "start", "name": "Start", "exits": [], "features": []
                }}
            ],
            "kit": {"tables": {"enemies": {"goblin": {"id": "goblin", "name": "Goblin", "hp": 7, "ac": 15}}}},
            "rows": [{
                "id": "kit-goblin",
                "source": "bestiary",
                "action": "kit",
                "kind": "enemies",
                "slug": "goblin",
                "label": "Goblin",
                "selected": true
            }]
        });
        let committed: Value = serde_json::from_str(&commit_pack(
            &json!({
                "staging_root": staging,
                "scenarios_dir": scenarios,
                "rulesets_dir": rulesets,
                "session": session,
                "queue": queue,
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(committed["ok"], true, "{committed}");
        let written: Value =
            serde_json::from_str(&fs::read_to_string(&ruleset_path).unwrap()).unwrap();
        assert_eq!(written["kit"]["tables"]["enemies"]["goblin"]["hp"], 7);
        assert_eq!(written["kit"]["tables"]["enemies"]["goblin"]["ac"], 15);

        let empty_session = "kitnone";
        fs::create_dir_all(staging.join(empty_session)).unwrap();
        fs::write(&ruleset_path, &before).unwrap();
        let map_only: Value = serde_json::from_str(&commit_pack(
            &json!({
                "staging_root": staging,
                "scenarios_dir": scenarios,
                "rulesets_dir": rulesets,
                "session": empty_session,
                "queue": {
                    "session": empty_session,
                    "ruleset": "pack-rules",
                    "title": "Map Only",
                    "scenario_id": "map-only",
                    "ops": [
                        {"op": "set", "path": "starting_location", "value": "start"},
                        {"op": "upsert", "collection": "locations", "id": "start", "value": {
                            "id": "start", "name": "Start", "exits": [], "features": []
                        }}
                    ],
                    "kit": {"tables": {}},
                    "rows": []
                }
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(map_only["ok"], true, "{map_only}");
        assert_eq!(fs::read_to_string(&ruleset_path).unwrap(), before);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn requirement_28_a_failed_kit_leaves_no_scenario_and_no_one_elses_files() {
        let root = scratch("kit-refused");
        let scenarios = root.join("scenarios");
        let old_shelf = scenarios.join("quay.art");
        fs::create_dir_all(&old_shelf).unwrap();
        fs::write(old_shelf.join("mine.png"), b"mine").unwrap();
        let staging = root.join("pack-import");
        fs::create_dir_all(staging.join("s")).unwrap();
        fs::write(staging.join("s").join("map.png"), b"map").unwrap();
        let committed: Value = serde_json::from_str(&commit_pack(
            &json!({
                "staging_root": staging,
                "scenarios_dir": scenarios,
                "rulesets_dir": root.join("rulesets"),
                "session": "s",
                "queue": {
                    "session": "s", "ruleset": "gone", "title": "Quay", "scenario_id": "quay",
                    "ops": [],
                    "kit": {"tables": {"enemies": {"rat": {"id": "rat", "name": "Rat"}}}},
                    "rows": [{
                        "id": "map", "source": "map.png",
                        "local": staging.join("s").join("map.png"),
                        "action": "asset", "kind": "art", "slug": "map", "label": "Map",
                        "selected": true
                    }]
                }
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(committed["ok"], false, "{committed}");
        assert!(committed["issues"][0].as_str().unwrap().contains("gone"));
        let left: Vec<_> = fs::read_dir(&scenarios)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(left, ["quay.art"]);
        assert_eq!(fs::read(old_shelf.join("mine.png")).unwrap(), b"mine");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn prune_keeps_a_session_whose_queue_was_saved_recently() {
        let root = scratch("prune-queue");
        let staging = root.join("pack-import");
        let session = staging.join("live-session");
        fs::create_dir_all(&session).unwrap();
        fs::write(session.join("queue.json"), "{}").unwrap();
        let old = SystemTime::now() - std::time::Duration::from_secs(3 * 24 * 3600);
        filetime_set(&session, old);
        prune_staging(&staging);
        assert!(session.join("queue.json").is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_expands_a_home_relative_pack_path() {
        let home = home_dir();
        let pack = home.join(format!("enedi-pack-home-{}", std::process::id()));
        let _ = fs::remove_dir_all(&pack);
        fs::create_dir_all(&pack).unwrap();
        fs::write(pack.join("brief.txt"), "Lantern Ferry").unwrap();
        let root = scratch("home-scan");
        let staging = root.join("pack-import");
        fs::create_dir_all(&staging).unwrap();
        let scanned: Value = serde_json::from_str(&scan_pack(
            &json!({
                "staging_root": staging,
                "local_path": format!("~/{}", pack.file_name().unwrap().to_string_lossy()),
                "ruleset": "pack-rules",
                "provider": "scripted",
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(scanned["ok"], true, "{scanned}");
        assert!(scanned["queue"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["source"] == "brief.txt"));
        let _ = fs::remove_dir_all(&pack);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_skips_an_incomplete_drive_download() {
        let root = scratch("partial-scan");
        let pack = root.join("pack");
        fs::create_dir_all(&pack).unwrap();
        fs::write(pack.join("brief.txt"), "Lantern Ferry").unwrap();
        fs::write(pack.join("brief.txt.enedi-part"), "trunc").unwrap();
        let staging = root.join("pack-import");
        fs::create_dir_all(&staging).unwrap();
        let scanned: Value = serde_json::from_str(&scan_pack(
            &json!({
                "staging_root": staging,
                "local_path": pack,
                "ruleset": "pack-rules",
                "provider": "scripted",
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(scanned["ok"], true, "{scanned}");
        let sources: Vec<&str> = scanned["queue"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["source"].as_str())
            .collect();
        assert!(sources.contains(&"brief.txt"), "{sources:?}");
        assert!(
            !sources.iter().any(|source| source.ends_with(".enedi-part")),
            "{sources:?}"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn failed_preview_keeps_validation_issues_as_a_list() {
        let mut queue = json!({});
        store_preview(&mut queue, Err("starting_location is missing".into()));
        assert_eq!(queue["validation_ok"], false);
        assert_eq!(
            queue["validation_issues"],
            json!(["starting_location is missing"])
        );
    }

    fn filetime_set(path: &Path, when: SystemTime) {
        let file = open_timestamp_target(path).unwrap();
        file.set_modified(when).unwrap();
    }

    fn open_timestamp_target(path: &Path) -> std::io::Result<fs::File> {
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Windows refuses File::open on a directory with Access is denied.
            fs::OpenOptions::new()
                .write(true)
                .custom_flags(0x0200_0000)
                .open(path)
        }
        #[cfg(not(windows))]
        {
            fs::File::open(path)
        }
    }
}
