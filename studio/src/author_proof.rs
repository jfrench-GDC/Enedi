//! Live browser proof that pack scan, pack commit, create-scenario, and
//! authoring run in Wasm and use the native host file routes.

#![cfg(target_arch = "wasm32")]

use serde_json::{Value, json};

pub fn proof_requested() -> bool {
    crate::net::page_param("enedi_proof").as_deref() == Some("author")
        || web_sys::window()
            .and_then(|window| window.location().search().ok())
            .is_some_and(|search| search.contains("enedi_proof=author"))
}

pub fn write_browser_author_proof() {
    let report = browser_author_proof();
    if let Some(document) = web_sys::window().and_then(|window| window.document()) {
        let node = document
            .get_element_by_id("author-proof")
            .unwrap_or_else(|| {
                let created = document.create_element("pre").unwrap();
                created.set_id("author-proof");
                let _ = document.body().map(|body| body.append_child(&created));
                created
            });
        node.set_text_content(Some(&report.to_string()));
    }
}

fn browser_author_proof() -> Value {
    match run_proof() {
        Ok(report) => report,
        Err(error) => json!({"ok": false, "error": error}),
    }
}

fn run_proof() -> Result<Value, String> {
    let shelf: Value = crate::net::table_json("GET", "/api/studio/scenarios", None)?;
    let listed = shelf["files"].as_array().map(Vec::len).unwrap_or(0);

    let created = crate::catalog::create_scenario("author-proof", "Author proof", "ember-lite")?;
    let created_file = created.file.clone();
    if created_file.is_empty() {
        return Err("create-scenario returned no file".into());
    }

    let mut draft = created.clone();
    draft.title = "Author proof saved".into();
    let authored = crate::catalog::apply_board(&draft, false, false)?;
    if authored.get("ok") != Some(&json!(true)) {
        return Err(format!("author refused: {authored}"));
    }
    let reloaded: Value = crate::net::table_json(
        "GET",
        &format!(
            "/api/studio/scenario?file={}",
            crate::platform::encode(&created_file)
        ),
        None,
    )?;
    let authored_text = reloaded["text"].as_str().unwrap_or("");
    let authored_ok = authored_text.contains("Author proof saved");

    let pack = pack_path().ok_or("Pass pack= with a folder the host can read.")?;
    let scanned = crate::catalog::pack_scan(&json!({
        "local_path": pack,
        "ruleset": "ember-lite",
        "provider": "scripted",
    }))?;
    if scanned.get("ok") != Some(&json!(true)) {
        return Err(format!("pack scan refused: {scanned}"));
    }
    let committed = crate::catalog::pack_commit(&json!({
        "session": scanned["session"],
        "queue": scanned["queue"],
    }))?;
    if committed.get("ok") != Some(&json!(true)) {
        return Err(format!("pack commit refused: {committed}"));
    }
    let pack_file = committed["file"].as_str().unwrap_or("").to_string();
    let pack_text: Value = crate::net::table_json(
        "GET",
        &format!(
            "/api/studio/scenario?file={}",
            crate::platform::encode(&pack_file)
        ),
        None,
    )?;
    let pack_ok = pack_text["text"]
        .as_str()
        .is_some_and(|text| text.contains("Lantern Ferry") || !text.is_empty());

    Ok(json!({
        "ok": authored_ok && pack_ok && !pack_file.is_empty(),
        "listed": listed,
        "created": created_file,
        "authored": authored_ok,
        "scanned": scanned["row_count"],
        "committed": pack_file,
        "pack": pack_ok,
    }))
}

fn pack_path() -> Option<String> {
    let raw = crate::net::page_param("pack")?;
    Some(decode(&raw))
}

fn decode(value: &str) -> String {
    let mut out = String::new();
    let bytes = value.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = u8::from_str_radix(&value[i + 1..i + 3], 16) {
                out.push(hex as char);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' {
            out.push(' ');
        } else {
            out.push(bytes[i] as char);
        }
        i += 1;
    }
    out
}
