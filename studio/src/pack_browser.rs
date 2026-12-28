//! Browser pack scan, queue, and commit. The host lists and reads files.
//! Conversion, harvest, and the written scenario stay in this process.

use serde_json::{Map, Value, json};

const STUB_START: &str = "start";
const QUEUE_KEY: &str = "enedi.studio.pack.queues";

pub fn scan(payload: &Value) -> Result<Value, String> {
    let ruleset = payload["ruleset"]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "Choose a ruleset first.".to_string())?;
    let local_path = payload["local_path"].as_str().unwrap_or("").trim();
    if local_path.is_empty() {
        return Err("Paste a folder or PDF path first.".into());
    }
    let listing: Value = crate::net::table_json(
        "GET",
        &format!(
            "/api/studio/pack-folder?path={}",
            crate::platform::encode(local_path)
        ),
        None,
    )?;
    let files = listing["files"].as_array().cloned().unwrap_or_default();
    if files.is_empty() {
        return Err("That folder has no files to import.".into());
    }
    let session = session_id();
    let mut queue = build_queue(&files, &session, ruleset);
    enrich_queue(&mut queue, local_path)?;
    store_queue(&session, &queue)?;
    Ok(json!({
        "ok": true,
        "session": session,
        "queue": queue,
        "row_count": queue["rows"].as_array().map(Vec::len).unwrap_or(0),
        "title": queue["title"],
    }))
}

pub fn save_queue(payload: &Value) -> Result<Value, String> {
    let session = payload["session"].as_str().unwrap_or("");
    if session.is_empty() {
        return Err("Unknown pack session.".into());
    }
    let queue = payload
        .get("queue")
        .cloned()
        .ok_or_else(|| "queue mapping required".to_string())?;
    store_queue(session, &queue)?;
    Ok(json!({"ok": true, "queue": queue}))
}

pub fn commit(payload: &Value) -> Result<Value, String> {
    let session = payload["session"].as_str().unwrap_or("");
    let queue = if payload.get("queue").is_some_and(Value::is_object) {
        payload["queue"].clone()
    } else {
        load_queue(session)?
    };
    let ruleset = queue["ruleset"]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "Choose a ruleset first.".to_string())?;
    let title = queue["title"]
        .as_str()
        .filter(|value| !value.is_empty())
        .unwrap_or("Imported Pack");
    let mut scenario_id = queue["scenario_id"]
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            let candidate = enedi_core::pack_harvest::slug(title);
            if candidate.is_empty() {
                "imported-pack".into()
            } else {
                candidate
            }
        });
    let ops = queue["ops"].as_array().cloned().unwrap_or_default();
    let preview = apply_ops(&minimal_document(ruleset, &scenario_id, title), &ops)?;
    let accepted = accept_document(&preview)?;
    let file = unique_file(&scenario_id)?;
    scenario_id = file.trim_end_matches(".yaml").to_string();
    let mut document = accepted;
    document["id"] = json!(scenario_id);
    let text = format!(
        "# Written by the pack importer.\n{}",
        enedi_core::yaml_out::to_string(&document)?
    );
    let written: Value = crate::net::table_json(
        "POST",
        "/api/studio/scenario",
        Some(&json!({"file": file, "text": text})),
    )?;
    Ok(json!({
        "ok": true,
        "file": written.get("file").cloned().unwrap_or(json!(file)),
        "scenario_id": scenario_id,
        "warnings": enedi_core::pack_harvest::import_warnings(&queue, &document),
        "document": document,
    }))
}

fn build_queue(files: &[Value], session: &str, ruleset: &str) -> Value {
    let mut rows = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let rel = file["path"]
            .as_str()
            .or_else(|| file["name"].as_str())
            .unwrap_or("file");
        let mapped: Value =
            serde_json::from_str(&enedi_core::pack::classify_path(rel)).unwrap_or(json!({}));
        let stem = std::path::Path::new(rel)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(rel);
        let slug = {
            let candidate = enedi_core::pack_harvest::slug(stem);
            if candidate.is_empty() {
                enedi_core::pack_harvest::slug(mapped["label"].as_str().unwrap_or("entry"))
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
            enedi_core::pack_harvest::title_from_stem(label)
        } else {
            label.to_string()
        };
        let confidence = mapped["confidence"].as_f64().unwrap_or(0.55);
        rows.push(json!({
            "id": format!("row-{}-{}", index + 1, slug).chars().take(60).collect::<String>(),
            "source": rel,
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

/// How much of one PDF a scan reads.
const PDF_CHARS: usize = 120_000;

fn enrich_queue(queue: &mut Value, root: &str) -> Result<(), String> {
    let mut pdf_texts = Vec::new();
    let mut title_hint = queue["title"].as_str().unwrap_or("").to_string();
    if let Some(rows) = queue["rows"].as_array_mut() {
        for (at, row) in rows.iter_mut().enumerate() {
            if row["action"] != "pdf" {
                continue;
            }
            let rel = row["source"].as_str().unwrap_or("").to_string();
            let file: Value = crate::net::table_json(
                "GET",
                &format!(
                    "/api/studio/pack-file?path={}&file={}",
                    crate::platform::encode(root),
                    crate::platform::encode(&rel)
                ),
                None,
            )?;
            let bytes = decode_file(&file)?;
            let extracted: Value =
                serde_json::from_str(&enedi_core::pack::extract_pdf_text_bytes(&bytes, PDF_CHARS))
                    .unwrap_or(json!({}));
            let text = extracted["text"].as_str().unwrap_or("").to_string();
            if text.trim().is_empty() {
                row["status"] = json!("needs_fix");
                row["issues"] = json!([enedi_core::pack_harvest::pdf_fault(&extracted)]);
                row["selected"] = json!(false);
                continue;
            }
            pdf_texts.push((at, text.clone()));
            let from_file = enedi_core::pack_harvest::title_from_stem(
                std::path::Path::new(&rel)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(""),
            );
            let guessed = enedi_core::pack_harvest::guess_title(&text);
            let pick = if !guessed.is_empty()
                && !enedi_core::pack_harvest::looks_like_sentence(&guessed)
                && guessed.len() <= 48
            {
                guessed
            } else if !from_file.is_empty() {
                from_file
            } else {
                row["label"].as_str().unwrap_or("").to_string()
            };
            if title_hint.is_empty() {
                title_hint = pick;
            }
            row["payload"] = json!({"chars": text.len(), "path": rel});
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
        enedi_core::pack_harvest::setup_from_pdf_text(&joined, &title_hint)
    };
    let mut ops = vec![
        json!({"op": "set", "path": "title", "value": title_hint}),
        json!({"op": "set", "path": "setup", "value": if setup.is_empty() { "Opening." } else { setup.as_str() }}),
        json!({"op": "set", "path": "starting_location", "value": STUB_START}),
        json!({"op": "upsert", "collection": "locations", "id": STUB_START, "value": {
            "id": STUB_START, "name": "Starting Place", "exits": [], "features": []
        }}),
    ];
    let mut kit = json!({"kinds": [], "tables": {}});
    if !pdf_texts.is_empty() {
        let appendix = enedi_core::pack_harvest::kit_from_pdf_text(&joined);
        kit = appendix.clone();
        let harvest = enedi_core::pack_harvest::harvest_adventure_body(
            &joined,
            &appendix["enemies"],
            &title_hint,
        );
        let body_ops = enedi_core::pack_harvest::body_harvest_to_ops(&harvest);
        if !body_ops.is_empty() {
            ops.retain(|op| {
                !(op["op"] == "upsert"
                    && op["collection"] == "locations"
                    && op["id"].as_str() == Some(STUB_START))
            });
            ops.extend(body_ops);
        }
    }
    queue["title"] = json!(title_hint);
    queue["ops"] = json!(ops);
    queue["kit"] = kit;
    queue["ai_issues"] = json!(["heuristic scaffold"]);
    let title = queue["title"].as_str().unwrap_or("").to_string();
    let ruleset = queue["ruleset"].as_str().unwrap_or("").to_string();
    let ops = queue["ops"].as_array().cloned().unwrap_or_default();
    let document = apply_ops(&minimal_document(&ruleset, "imported-pack", &title), &ops)?;
    enedi_core::pack_harvest::note_unplaced(queue, &pdf_texts, PDF_CHARS, &document);
    Ok(())
}

fn decode_file(file: &Value) -> Result<Vec<u8>, String> {
    if let Some(text) = file.get("text").and_then(Value::as_str) {
        return Ok(text.as_bytes().to_vec());
    }
    let encoded = file
        .get("base64")
        .and_then(Value::as_str)
        .ok_or_else(|| "The host sent an unreadable pack file.".to_string())?;
    decode_base64(encoded)
}

fn decode_base64(text: &str) -> Result<Vec<u8>, String> {
    fn val(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < clean.len() {
        let a = val(clean[i]).ok_or("The host sent an unreadable pack file.")?;
        let b = clean.get(i + 1).copied().and_then(val).unwrap_or(0);
        let c = clean
            .get(i + 2)
            .copied()
            .filter(|b| *b != b'=')
            .and_then(val);
        let d = clean
            .get(i + 3)
            .copied()
            .filter(|b| *b != b'=')
            .and_then(val);
        out.push((a << 2) | (b >> 4));
        if let Some(c) = c {
            out.push((b << 4) | (c >> 2));
            if let Some(d) = d {
                out.push((c << 6) | d);
            }
        }
        i += 4;
    }
    Ok(out)
}

fn minimal_document(ruleset: &str, scenario_id: &str, title: &str) -> Value {
    json!({
        "id": scenario_id,
        "title": if title.is_empty() { scenario_id } else { title },
        "ruleset": ruleset,
        "setup": "Opening.",
        "starting_location": STUB_START,
        "locations": [
            {"id": STUB_START, "name": "Starting Place", "exits": [], "features": []},
        ],
        "party": [{"id": "pc", "name": "Adventurer", "kind": "pc"}],
        "npcs": [],
        "items": [],
        "facts": [],
        "encounters": [],
        "objectives": [],
        "reactions": [],
    })
}

fn apply_ops(current: &Value, ops: &[Value]) -> Result<Value, String> {
    let mut doc = current.clone();
    for (index, op) in ops.iter().enumerate() {
        let kind = op["op"].as_str().unwrap_or("").to_lowercase();
        match kind.as_str() {
            "set" => {
                let path = op["path"].as_str().unwrap_or("");
                doc[path] = op.get("value").cloned().unwrap_or(Value::Null);
            }
            "upsert" | "remove" => {
                let collection = op["collection"].as_str().unwrap_or("");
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
                if kind == "remove" {
                    if let Some(at) = found {
                        list.remove(at);
                    }
                } else {
                    let mut value = op
                        .get("value")
                        .cloned()
                        .filter(Value::is_object)
                        .ok_or_else(|| format!("op {index}: upsert requires a mapping value"))?;
                    value["id"] = json!(id);
                    if let Some(at) = found {
                        list[at] = value;
                    } else {
                        list.push(value);
                    }
                }
            }
            other => return Err(format!("op {index}: unknown op {other:?}")),
        }
    }
    Ok(doc)
}

fn accept_document(doc: &Value) -> Result<Value, String> {
    let text = serde_json::to_string(doc).map_err(|err| err.to_string())?;
    let report: Value = serde_json::from_str(&enedi_core::content::import_scenario(&text))
        .map_err(|err| err.to_string())?;
    if report["ok"] == true {
        Ok(report["document"].clone())
    } else {
        Err(report["diagnostics"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["message"].as_str().map(str::to_string))
            .collect::<Vec<_>>()
            .join(" · "))
    }
}

fn unique_file(scenario_id: &str) -> Result<String, String> {
    let shelf: Value = crate::net::table_json("GET", "/api/studio/scenarios", None)?;
    let taken: Vec<String> = shelf["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["file"].as_str().map(str::to_string))
        .collect();
    let mut file = format!("{scenario_id}.yaml");
    let mut n = 2;
    while taken.iter().any(|name| name == &file) {
        file = format!("{scenario_id}-{n}.yaml");
        n += 1;
    }
    Ok(file)
}

fn session_id() -> String {
    let now = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{now:x}").chars().rev().take(12).collect()
}

fn store_queue(session: &str, queue: &Value) -> Result<(), String> {
    let mut queues = load_queues();
    queues.insert(session.to_string(), queue.clone());
    crate::net::store(
        QUEUE_KEY,
        Some(&serde_json::to_string(&queues).map_err(|err| err.to_string())?),
    )
}

fn load_queue(session: &str) -> Result<Value, String> {
    load_queues()
        .remove(session)
        .ok_or_else(|| format!("Unknown pack session {session}"))
}

fn load_queues() -> Map<String, Value> {
    crate::net::stored(QUEUE_KEY)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}
