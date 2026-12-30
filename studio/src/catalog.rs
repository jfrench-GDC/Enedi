//! The scenario files in `engine/scenarios` and the rules books the editor already has.
//!
//! A file with no places or no starting place stays off the shelf, the same way the library page skips it.

#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::process::Command;

use serde::Deserialize;
use serde_yaml::Value;

use crate::model::{
    Book, Check, ClockBeat, Door, EngineSpec, Fact, Family, Feature, Item, KernelCatalog,
    KernelPreview, KernelSpec, Layer, Person, Place, Prose, QuorumKernel, QuorumPreview, Scenario,
    Sheet, SheetField, Sound, Threat,
};

#[derive(Deserialize)]
struct RulesFile {
    families: Vec<Family>,
    books: Vec<Book>,
    #[serde(default)]
    kernel_catalog: KernelCatalog,
}

/// The browser reads the host's scenario folder through the table that served the page.
#[cfg(target_arch = "wasm32")]
pub fn scenarios() -> Vec<Scenario> {
    #[derive(Deserialize)]
    struct File {
        file: String,
        text: String,
        #[serde(default)]
        journal_text: Option<String>,
    }
    #[derive(Deserialize)]
    struct Shelf {
        files: Vec<File>,
    }
    let Ok(shelf) = crate::net::table_json::<Shelf>("GET", "/api/studio/scenarios", None) else {
        return Vec::new();
    };
    shelved(
        shelf
            .files
            .iter()
            .filter_map(|file| {
                parse_scenario(
                    std::path::Path::new(&file.file),
                    &file.text,
                    file.journal_text.as_deref(),
                )
            })
            .collect(),
    )
}

#[cfg(not(target_arch = "wasm32"))]
pub fn scenarios() -> Vec<Scenario> {
    let root = crate::hold::scenarios_dir();
    let entries =
        fs::read_dir(&root).unwrap_or_else(|err| panic!("read {}: {err}", root.display()));
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext == "yaml" || ext == "yml")
        })
        .collect();
    files.sort();
    shelved(
        files
            .iter()
            .filter_map(|path| read_scenario(path))
            .collect(),
    )
}

fn shelved(mut scenarios: Vec<Scenario>) -> Vec<Scenario> {
    scenarios.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    scenarios
}

pub fn rules() -> (Vec<Family>, Vec<Book>, KernelCatalog) {
    crate::rules_catalog::load().unwrap_or_else(|_| {
        let file: RulesFile =
            serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/rules.json")))
                .expect("rules catalog");
        (file.families, file.books, file.kernel_catalog)
    })
}

pub fn save_rules(book: &Book, as_owner: bool) -> Result<Book, String> {
    crate::rules_catalog::save(book, as_owner)
}

pub fn reset_rules(book: &Book) -> Result<Book, String> {
    crate::rules_catalog::reset(book)
}

/// Run a ruleset's creation rules over a builder draft (`{id, sheet, roll?, rev}`).
pub fn check_character(request: &serde_json::Value) -> Result<serde_json::Value, String> {
    crate::rules_catalog::check_character(request)
}

/// What a place plays at under a climate, weather and a held light, by the engine's own rules
/// (`{world, status, weather, held}`).
pub fn light_reading(request: &serde_json::Value) -> Result<serde_json::Value, String> {
    crate::rules_catalog::light_reading(request)
}

pub fn check_kernel(spec: &EngineSpec) -> Result<EngineSpec, String> {
    crate::rules_catalog::check_kernel(spec)
}

pub fn preview_kernel(spec: &KernelSpec, action: &str, face: i64) -> Result<KernelPreview, String> {
    crate::rules_catalog::preview_kernel(spec, action, face)
}

pub fn preview_quorum(
    spec: &QuorumKernel,
    action: &str,
    role: &str,
) -> Result<QuorumPreview, String> {
    crate::rules_catalog::preview_quorum(spec, action, role)
}

pub fn save_kernel(working: &Book, spec: &EngineSpec) -> Result<Book, String> {
    save_kernel_with(working, spec, || Command::new("true"))
}

fn save_kernel_with(
    working: &Book,
    spec: &EngineSpec,
    command: impl Fn() -> Command,
) -> Result<Book, String> {
    let mut book = if working.revision.is_empty() {
        working.clone()
    } else {
        // Use the published document so Engine Save doesn't publish open
        // Screen/Book drafts. Save checks the revision again.
        let (_, books, _) = rules();
        books
            .into_iter()
            .find(|book| book.id == working.id && book.revision == working.revision)
            .ok_or("This ruleset changed on disk. Reopen Studio to load the latest version.")?
    };
    book.kernels = Some(serde_json::to_value(spec).map_err(|error| error.to_string())?);
    let _ = command;
    crate::rules_catalog::save(&book, false)
}

/// Create a minimal scenario YAML through the Rust writer and return the reloaded shelf entry.
pub fn create_scenario(id: &str, title: &str, ruleset: &str) -> Result<Scenario, String> {
    let payload = serde_json::json!({
        "scenario_id": id,
        "title": title,
        "ruleset": ruleset,
    });
    #[cfg(target_arch = "wasm32")]
    let result = create_scenario_in_page(&payload)?;
    #[cfg(not(target_arch = "wasm32"))]
    let result = create_scenario_file(&payload)?;
    let file = result
        .get("file")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "create_scenario returned no file".to_string())?;
    let path = crate::hold::scenarios_dir().join(file);
    read_scenario(&path).ok_or_else(|| format!("Could not reload {file}"))
}

#[cfg(not(target_arch = "wasm32"))]
fn create_scenario_file(payload: &serde_json::Value) -> Result<serde_json::Value, String> {
    let report = pack_launch_json(enedi_core::pack_launch::create_scenario(
        &crate::hold::scenarios_dir().to_string_lossy(),
        payload["scenario_id"].as_str().unwrap_or("imported-pack"),
        payload["title"].as_str().unwrap_or("Imported Pack"),
        payload["ruleset"].as_str().unwrap_or("ember-lite"),
        &crate::hold::rulesets_dir().to_string_lossy(),
    ))?;
    if report.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(pack_issues(&report, "Could not create the scenario."));
    }
    Ok(report)
}

pub fn pack_scan(payload: &serde_json::Value) -> Result<serde_json::Value, String> {
    pack_import_cmd("--scan", payload)
}

pub fn pack_commit(payload: &serde_json::Value) -> Result<serde_json::Value, String> {
    pack_import_cmd("--commit", payload)
}

pub fn pack_save_queue(payload: &serde_json::Value) -> Result<serde_json::Value, String> {
    pack_import_cmd("--save-queue", payload)
}

#[cfg(target_arch = "wasm32")]
fn pack_import_cmd(flag: &str, payload: &serde_json::Value) -> Result<serde_json::Value, String> {
    match flag {
        "--scan" => crate::pack_browser::scan(payload),
        "--save-queue" => crate::pack_browser::save_queue(payload),
        "--commit" => crate::pack_browser::commit(payload),
        other => Err(format!("that pack action is not available ({other})")),
    }
}

/// Copy the whole file, its journal and its artwork. The board holds only part of a
/// scenario, so a copy made from the board would drop the rest.
pub fn copy_scenario(
    source: &Scenario,
    id: &str,
    title: &str,
    credit: &crate::model::Credits,
) -> Result<Scenario, String> {
    let body = serde_json::json!({
        "file": source.file, "id": id, "title": title,
        "credit": {
            "designer": credit.designer, "author": credit.author,
            "publisher": credit.publisher, "developer": credit.developer,
        },
    });
    #[cfg(target_arch = "wasm32")]
    let made: serde_json::Value =
        crate::net::table_json("POST", "/api/studio/scenario-copy", Some(&body))?;
    #[cfg(not(target_arch = "wasm32"))]
    let made = enedi_core::scenario_file::copy(&crate::hold::scenarios_dir(), &body)?;
    let file = made["file"].as_str().ok_or("The copy returned no file.")?;
    read_scenario(&crate::hold::scenarios_dir().join(file))
        .ok_or_else(|| format!("Could not reload {file}"))
}

#[cfg(target_arch = "wasm32")]
fn create_scenario_in_page(payload: &serde_json::Value) -> Result<serde_json::Value, String> {
    let ruleset = payload["ruleset"].as_str().unwrap_or("").trim();
    if ruleset.is_empty() {
        return Err("Choose a ruleset first.".into());
    }
    let mut sid = enedi_core::pack_harvest::slug(payload["scenario_id"].as_str().unwrap_or(""));
    if sid.is_empty() {
        sid = "imported-pack".into();
    }
    let title = payload["title"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(sid.as_str())
        .to_string();
    let shelf: serde_json::Value = crate::net::table_json("GET", "/api/studio/scenarios", None)?;
    let taken: Vec<String> = shelf["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["file"].as_str().map(str::to_string))
        .collect();
    let mut file = format!("{sid}.yaml");
    let mut n = 2;
    while taken.iter().any(|name| name == &file) {
        sid = format!(
            "{}-{n}",
            payload["scenario_id"]
                .as_str()
                .map(enedi_core::pack_harvest::slug)
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "imported-pack".into())
        );
        file = format!("{sid}.yaml");
        n += 1;
    }
    let document = serde_json::json!({
        "id": sid,
        "title": title,
        "ruleset": ruleset,
        "setup": "Opening.",
        "starting_location": "start",
        "locations": [{"id": "start", "name": "Starting Place", "exits": [], "features": []}],
        "party": [{"id": "pc", "name": "Adventurer", "kind": "pc"}],
        "npcs": [],
        "items": [],
        "facts": [],
        "encounters": [],
        "objectives": [],
        "reactions": [],
    });
    let text = format!(
        "# Written by the scenario editor.\n{}",
        enedi_core::yaml_out::to_string(&document)?
    );
    crate::net::table_json(
        "POST",
        "/api/studio/scenario",
        Some(&serde_json::json!({"file": file, "text": text})),
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn pack_import_cmd(flag: &str, payload: &serde_json::Value) -> Result<serde_json::Value, String> {
    let mut body = payload.clone();
    body["staging_root"] = serde_json::json!(pack_staging_root());
    body["scenarios_dir"] = serde_json::json!(crate::hold::scenarios_dir());
    body["rulesets_dir"] = serde_json::json!(crate::hold::rulesets_dir());
    if flag == "--scan" {
        stage_drive_pack(&mut body)?;
        let report = pack_launch_json(enedi_core::pack_launch::scan_pack(&body.to_string()))?;
        if report.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            return Err(pack_issues(&report, "Pack scan failed."));
        }
        return Ok(report);
    }
    if flag == "--save-queue" {
        let report = pack_launch_json(enedi_core::pack_launch::save_queue(&body.to_string()))?;
        if report.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            return Err(pack_issues(&report, "Could not save the pack queue."));
        }
        return Ok(report);
    }
    pack_launch_json(enedi_core::pack_launch::commit_pack(&body.to_string()))
}

#[cfg(not(target_arch = "wasm32"))]
fn pack_staging_root() -> PathBuf {
    let root = crate::hold::data_root().join("pack-import");
    let _ = fs::create_dir_all(&root);
    root
}

#[cfg(not(target_arch = "wasm32"))]
fn pack_launch_json(raw: String) -> Result<serde_json::Value, String> {
    serde_json::from_str(&raw).map_err(|err| err.to_string())
}

#[cfg(not(target_arch = "wasm32"))]
fn pack_issues(report: &serde_json::Value, fallback: &str) -> String {
    report
        .get("issues")
        .and_then(|v| v.as_array())
        .map(|rows| {
            rows.iter()
                .filter_map(|v| v.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        })
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

#[cfg(not(target_arch = "wasm32"))]
fn stage_drive_pack(body: &mut serde_json::Value) -> Result<(), String> {
    let local = body["local_path"].as_str().unwrap_or("").trim();
    if !local.is_empty() {
        return Ok(());
    }
    let folder = body["folder"].as_str().unwrap_or("").trim().to_string();
    if folder.is_empty() {
        return Err("Paste a folder or PDF path first.".into());
    }
    let folder_id = crate::pack_import::parse_folder_id(&folder)?;
    let mut token = body["token"].as_str().unwrap_or("").trim().to_string();
    if token.is_empty() {
        token = std::env::var("GOOGLE_DRIVE_TOKEN").unwrap_or_default();
    }
    if token.trim().is_empty() {
        return Err(
            "Connect Google Drive in Account (paste an OAuth access token), or set GOOGLE_DRIVE_TOKEN."
                .into(),
        );
    }
    let dest = pack_staging_root().join(format!(
        "drive-{}",
        web_time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    fs::create_dir_all(&dest).map_err(|err| err.to_string())?;
    let files = list_drive_folder(&folder_id, token.trim())?;
    for file in files {
        let rel = file["path"].as_str().unwrap_or("file");
        let Ok(path) = contained_pack_path(&dest, rel) else {
            continue;
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        if path.is_file() {
            continue;
        }
        if download_drive_file(file["id"].as_str().unwrap_or(""), &path, token.trim()).is_err() {
            discard_incomplete_download(&path);
            continue;
        }
    }
    body["local_path"] = serde_json::json!(dest);
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn contained_pack_path(root: &std::path::Path, rel: &str) -> Result<std::path::PathBuf, String> {
    let rel = rel.replace('\\', "/");
    if rel.starts_with('/')
        || rel
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(format!("The pack has an unsafe path ({rel})."));
    }
    let path = root.join(&rel);
    if !path.starts_with(root) {
        return Err(format!("The pack has an unsafe path ({rel})."));
    }
    Ok(path)
}

#[cfg(not(target_arch = "wasm32"))]
fn list_drive_folder(folder_id: &str, token: &str) -> Result<Vec<serde_json::Value>, String> {
    let mut out = Vec::new();
    walk_drive_folder(folder_id, "", token, &mut out)?;
    Ok(out)
}

#[cfg(not(target_arch = "wasm32"))]
fn walk_drive_folder(
    parent: &str,
    prefix: &str,
    token: &str,
    out: &mut Vec<serde_json::Value>,
) -> Result<(), String> {
    let mut page = String::new();
    loop {
        let query = format!("'{parent}' in parents and trashed=false");
        let mut url = format!(
            "https://www.googleapis.com/drive/v3/files?q={}&fields=nextPageToken,files(id,name,mimeType,size)&pageSize=100&supportsAllDrives=true&includeItemsFromAllDrives=true",
            quote_query(&query)
        );
        if !page.is_empty() {
            url.push_str("&pageToken=");
            url.push_str(&quote_query(&page));
        }
        let body = drive_json(&url, token)?;
        for row in body["files"].as_array().into_iter().flatten() {
            let name = row["name"].as_str().unwrap_or("file");
            if name.is_empty()
                || name == "."
                || name == ".."
                || name.contains('/')
                || name.contains('\\')
            {
                continue;
            }
            let mime = row["mimeType"].as_str().unwrap_or("");
            let rel = if prefix.is_empty() {
                name.to_string()
            } else {
                format!("{prefix}/{name}")
            };
            if mime == "application/vnd.google-apps.folder" {
                walk_drive_folder(row["id"].as_str().unwrap_or(""), &rel, token, out)?;
            } else {
                out.push(serde_json::json!({
                    "id": row["id"],
                    "name": name,
                    "path": rel.replace('\\', "/"),
                    "mime": mime,
                    "size": row["size"].as_i64().unwrap_or(0),
                }));
            }
        }
        page = body["nextPageToken"].as_str().unwrap_or("").to_string();
        if page.is_empty() {
            break;
        }
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn download_drive_file(file_id: &str, dest: &std::path::Path, token: &str) -> Result<(), String> {
    if file_id.is_empty() {
        return Err("Drive file id missing.".into());
    }
    let url = format!(
        "https://www.googleapis.com/drive/v3/files/{file_id}?alt=media&supportsAllDrives=true"
    );
    let response = ureq::get(&url)
        .set("Authorization", &format!("Bearer {token}"))
        .call()
        .map_err(|err| format!("Drive download failed: {err}"))?;
    let mut reader = response.into_reader();
    write_complete_download(dest, &mut reader)
}

#[cfg(not(target_arch = "wasm32"))]
fn partial_download_path(dest: &std::path::Path) -> std::path::PathBuf {
    let name = dest
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    dest.with_file_name(format!("{name}.enedi-part"))
}

#[cfg(not(target_arch = "wasm32"))]
fn discard_incomplete_download(dest: &std::path::Path) {
    let _ = fs::remove_file(partial_download_path(dest));
}

#[cfg(not(target_arch = "wasm32"))]
fn write_complete_download(dest: &std::path::Path, reader: &mut impl Read) -> Result<(), String> {
    if dest.is_file() {
        return Ok(());
    }
    let partial = partial_download_path(dest);
    let written = (|| {
        let mut file = fs::File::create(&partial).map_err(|err| err.to_string())?;
        std::io::copy(reader, &mut file).map_err(|err| err.to_string())?;
        file.flush().map_err(|err| err.to_string())?;
        fs::rename(&partial, dest).map_err(|err| err.to_string())?;
        Ok(())
    })();
    if written.is_err() {
        discard_incomplete_download(dest);
    }
    written
}

#[cfg(not(target_arch = "wasm32"))]
fn drive_json(url: &str, token: &str) -> Result<serde_json::Value, String> {
    let response = ureq::get(url)
        .set("Authorization", &format!("Bearer {token}"))
        .call()
        .map_err(|err| format!("Drive request failed: {err}"))?;
    let mut body = String::new();
    response
        .into_reader()
        .read_to_string(&mut body)
        .map_err(|err| format!("Drive listing could not be read: {err}"))?;
    serde_json::from_str(&body).map_err(|err| format!("Drive listing was not JSON: {err}"))
}

#[cfg(not(target_arch = "wasm32"))]
fn quote_query(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub fn apply_board(
    scene: &Scenario,
    dry: bool,
    as_owner: bool,
) -> Result<serde_json::Value, String> {
    apply_board_in(scene, dry, as_owner, &crate::hold::scenarios_dir())
}

pub(crate) fn apply_board_in(
    scene: &Scenario,
    dry: bool,
    as_owner: bool,
    root: &std::path::Path,
) -> Result<serde_json::Value, String> {
    if scene.file.is_empty() {
        return Err("Choose a scenario backed by a library file.".into());
    }
    let path = root.join(&scene.file);
    let base = parse_scenario(&path, &scene.source_yaml, scene.source_journal.as_deref())
        .ok_or("Reopen the scenario to recover its source document.")?;
    let mut body = serde_json::json!({
        "file": scene.file, "source": scene.source_yaml, "before": base,
        "after": scene, "dry": dry,
    });
    if as_owner {
        body["as_owner"] = serde_json::json!(true);
    }
    author(&body, root)
}

/// The host's scenario folder is the table's own in the browser, so `root` is the server's.
/// Authoring itself runs in this process. The host only reads and writes the file.
#[cfg(target_arch = "wasm32")]
fn author(body: &serde_json::Value, _root: &std::path::Path) -> Result<serde_json::Value, String> {
    let file = body
        .get("file")
        .and_then(|value| value.as_str())
        .ok_or("Choose a scenario from the local library.")?;
    if file.contains('/') || file.contains('\\') || file.contains("..") {
        return Err("Choose a scenario from the local library.".into());
    }
    let current: serde_json::Value = crate::net::table_json(
        "GET",
        &format!(
            "/api/studio/scenario?file={}",
            crate::platform::encode(file)
        ),
        None,
    )?;
    let text = current
        .get("text")
        .and_then(|value| value.as_str())
        .ok_or("Reopen the scenario to recover its source document.")?;
    let mut report = crate::scenario_author::apply_from_source(
        text,
        current.get("journal_text").and_then(|value| value.as_str()),
        body,
    )?;
    let dry = body
        .get("dry")
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    if dry || report.get("ok") != Some(&serde_json::json!(true)) {
        return Ok(report);
    }
    let written = report
        .get("text")
        .and_then(|value| value.as_str())
        .ok_or("The scenario writer returned no document.")?;
    let mut save = serde_json::json!({
        "file": file, "text": written, "revision": current["revision"],
    });
    if let (Some(journal_file), Some(journal_text)) = (
        report.get("journal_file").and_then(|value| value.as_str()),
        report.get("journal_text").and_then(|value| value.as_str()),
    ) {
        save["journal_file"] = serde_json::json!(journal_file);
        save["journal_text"] = serde_json::json!(journal_text);
    }
    let _: serde_json::Value = crate::net::table_json("POST", "/api/studio/scenario", Some(&save))?;
    report.as_object_mut().map(|object| {
        object.remove("text");
        object.remove("journal_text");
    });
    Ok(report)
}

#[cfg(not(target_arch = "wasm32"))]
fn author(body: &serde_json::Value, root: &std::path::Path) -> Result<serde_json::Value, String> {
    let file = body
        .get("file")
        .and_then(|value| value.as_str())
        .ok_or("Choose a scenario from the local library.")?;
    let path = root.join(file);
    if path.parent() != Some(root)
        || path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_none_or(|ext| ext != "yaml" && ext != "yml")
    {
        return Err("Choose a scenario from the local library.".into());
    }
    crate::scenario_author::apply_board(&path, body)
}

/// The scenario and journal as this session last read them.
pub fn held_source(scene: &Scenario) -> enedi_core::scenario_file::Source {
    let named = serde_yaml::from_str::<Value>(&scene.source_yaml)
        .ok()
        .and_then(|value| Some(value.get("journal_file")?.as_str()?.trim().to_string()));
    enedi_core::scenario_file::Source {
        text: scene.source_yaml.clone(),
        journal: named.zip(scene.source_journal.clone()),
    }
}

/// The scenario and journal as the host has them now.
#[cfg(target_arch = "wasm32")]
pub fn saved_source(name: &str) -> Result<enedi_core::scenario_file::Source, String> {
    #[derive(Deserialize)]
    struct File {
        text: String,
        journal_file: Option<String>,
        journal_text: Option<String>,
    }
    let file: File = crate::net::table_json(
        "GET",
        &format!(
            "/api/studio/scenario?file={}",
            crate::platform::encode(name)
        ),
        None,
    )?;
    Ok(enedi_core::scenario_file::Source {
        text: file.text,
        journal: file.journal_file.zip(file.journal_text),
    })
}

#[cfg(target_arch = "wasm32")]
pub fn read_scenario(path: &std::path::Path) -> Option<Scenario> {
    let source = saved_source(path.file_name()?.to_str()?).ok()?;
    let journal = source.journal.as_ref().map(|(_, text)| text.as_str());
    parse_scenario(path, &source.text, journal)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn read_scenario(path: &std::path::Path) -> Option<Scenario> {
    let source = enedi_core::scenario_file::read(path).ok()?;
    let journal = source.journal.as_ref().map(|(_, text)| text.as_str());
    parse_scenario(path, &source.text, journal)
}

/// The desktop and the page read a scenario from the same text the same way.
/// The open scenario as it would be saved now.
pub(crate) fn drafted(scene: &Scenario) -> Result<serde_json::Value, String> {
    let journal = scene.source_journal.as_deref();
    let base = parse_scenario(
        std::path::Path::new(&scene.file),
        &scene.source_yaml,
        journal,
    )
    .ok_or("Save this adventure once to see this.")?;
    let as_value = |scene: &Scenario| serde_json::to_value(scene).map_err(|err| err.to_string());
    crate::scenario_author::drafted(
        &scene.source_yaml,
        journal,
        &as_value(&base)?,
        &as_value(scene)?,
    )
}

fn parse_scenario(path: &std::path::Path, text: &str, journal: Option<&str>) -> Option<Scenario> {
    let report_text = enedi_core::content::import_scenario_parts(text, journal);
    let report: serde_json::Value = serde_json::from_str(&report_text).ok()?;
    if report.get("ok") != Some(&serde_json::Value::Bool(true)) {
        return None;
    }
    let document = report.get("document")?;
    let value: Value = serde_yaml::to_value(document).ok()?;
    let map = value.as_mapping()?;
    let id = field(map, "id");
    let starting = field(map, "starting_location");
    if id.is_empty() || starting.is_empty() {
        return None;
    }
    let places = places_of(map.get(Value::String("locations".into())));
    if places.is_empty() {
        return None;
    }
    let mut credit = credits_of(map);
    if credit.is_empty() {
        credit = scenario_credit_fallback(&id);
    }
    let built_in = bool_field(map, "built_in") || scenario_builtin_fallback(&id);
    Some(Scenario {
        id,
        title: field(map, "title"),
        ruleset: field(map, "ruleset"),
        file: path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_string(),
        source_yaml: text.to_owned(),
        source_journal: journal.map(str::to_owned),
        description: field(map, "description"),
        setup: field(map, "setup"),
        voice: field(map, "voice"),
        credit,
        built_in,
        art: field(map, "art"),
        starting,
        ending: field(map, "ending_location"),
        places,
        people: people_of(map.get(Value::String("npcs".into()))),
        items: items_of(map.get(Value::String("items".into()))),
        facts: facts_of(map.get(Value::String("facts".into()))),
        aims: aims_of(map.get(Value::String("objectives".into()))),
        threats: threats_of(map.get(Value::String("encounters".into()))),
        sheets: sheets_of(map.get(Value::String("party".into()))),
        reactions: reactions_of(map.get(Value::String("reactions".into()))),
        play: document["play"].clone(),
    })
}

fn bool_field(map: &serde_yaml::Mapping, key: &str) -> bool {
    match map.get(Value::String(key.into())) {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => {
            let text = text.trim().to_ascii_lowercase();
            text == "true" || text == "yes" || text == "1"
        }
        Some(Value::Number(number)) => number.as_i64() == Some(1),
        _ => false,
    }
}

fn scenario_builtin_fallback(id: &str) -> bool {
    matches!(
        id,
        "ember-hollow"
            | "minster-requiem"
            | "the-haunting"
            | "lattice-handshake"
            | "signal-accord"
            | "army-of-the-damned"
            | "year-zero-smoke"
            | "vampire-smoke"
    )
}

fn credits_of(map: &serde_yaml::Mapping) -> crate::model::Credits {
    if let Some(nested) = map
        .get(Value::String("credit".into()))
        .and_then(Value::as_mapping)
    {
        return crate::model::Credits {
            designer: field(nested, "designer"),
            author: field(nested, "author"),
            publisher: field(nested, "publisher"),
            developer: field(nested, "developer"),
        };
    }
    // Flat keys, or a legacy single credit string.
    let mut credit = crate::model::Credits {
        designer: field(map, "designer"),
        author: field(map, "author"),
        publisher: field(map, "publisher"),
        developer: field(map, "developer"),
    };
    if credit.is_empty() {
        let legacy = field(map, "credit");
        if !legacy.is_empty() {
            if let Some((left, right)) = legacy.split_once(" · ") {
                credit.designer = left.trim().into();
                credit.publisher = right.trim().into();
            } else {
                credit.designer = legacy;
            }
        }
    }
    credit
}

fn scenario_credit_fallback(id: &str) -> crate::model::Credits {
    match id {
        "the-haunting" => crate::model::Credits {
            designer: "Sandy Petersen".into(),
            author: "Chaosium".into(),
            publisher: "Chaosium".into(),
            developer: "Enedi".into(),
        },
        "minster-requiem" => crate::model::Credits::dicebound(),
        "lattice-handshake" | "signal-accord" => crate::model::Credits::enedi(),
        // Sample / mapped scenarios: Enedi packaged them, did not design or author them.
        "ember-hollow" => crate::model::Credits::developed_by_enedi(),
        "army-of-the-damned" => crate::model::Credits {
            author: "Community".into(),
            developer: "Enedi".into(),
            ..Default::default()
        },
        _ => crate::model::Credits::default(),
    }
}

fn places_of(value: Option<&Value>) -> Vec<Place> {
    rows(value)
        .filter_map(|map| {
            let id = field(map, "id");
            if id.is_empty() {
                return None;
            }
            Some(Place {
                id,
                name: field(map, "name"),
                description: field(map, "description"),
                exits: id_list(map.get(Value::String("exits".into()))),
                features: features_of(map.get(Value::String("features".into()))),
                ambience: field(map, "ambience"),
                ambience_gain: field(map, "ambience_gain"),
                ambience_triggers: Vec::new(),
                layers: layers_of(map.get(Value::String("ambience_layers".into()))),
                music: field(map, "music"),
                music_gain: field(map, "music_gain"),
                surface: field(map, "surface"),
                clock: clock_of(map.get(Value::String("clock".into()))),
                clocks: json_list(map.get(Value::String("clocks".into()))),
                climate: match map.get(Value::String("environment".into())) {
                    Some(Value::String(text)) => text.trim().to_string(),
                    _ => String::new(),
                },
                environment: json_text(map.get(Value::String("modifies".into()))),
                doors: doors_for_place(map),
            })
        })
        .collect()
}

fn features_of(value: Option<&Value>) -> Vec<Feature> {
    rows(value)
        .filter_map(|map| {
            let id = field(map, "id");
            if id.is_empty() {
                return None;
            }
            let sounds = map
                .get(Value::String("sounds".into()))
                .and_then(Value::as_mapping);
            let check = map
                .get(Value::String("check".into()))
                .and_then(Value::as_mapping);
            let prose = map
                .get(Value::String("prose".into()))
                .and_then(Value::as_mapping);
            Some(Feature {
                id,
                name: field(map, "name"),
                text: field(map, "text"),
                words: id_list(map.get(Value::String("words".into()))).join(", "),
                hidden: flag(map, "hidden"),
                check: Check {
                    ability: check.map(|row| field(row, "ability")).unwrap_or_default(),
                    tag: check.map(|row| field(row, "tag")).unwrap_or_default(),
                    dc: check.map(|row| field(row, "dc")).unwrap_or_default(),
                    partial: check.map(|row| field(row, "partial")).unwrap_or_default(),
                },
                prose: Prose {
                    fail: prose.map(|row| field(row, "fail")).unwrap_or_default(),
                    partial: prose.map(|row| field(row, "partial")).unwrap_or_default(),
                    open: prose.map(|row| field(row, "open")).unwrap_or_default(),
                },
                fail_sound: sound_at(sounds, "fail"),
                partial_sound: sound_at(sounds, "partial"),
                open_sound: sound_at(sounds, "open"),
                requires_item: field(map, "requires_item"),
                blocked_by: field(map, "blocked_by"),
                text_unblocked: field(map, "text_unblocked"),
                wake_encounter: field(map, "wake_encounter"),
            })
        })
        .collect()
}

/// `knife: {ask: {ability, cost}, force: {ability, dc, cost, needs_refusal}}`.
/// A cost is a number of points of the route's own ability, or `{Ability: n}`.
fn knife_routes_of(value: Option<&Value>) -> crate::model::KnifeRoutes {
    let route = |name: &str| {
        value
            .and_then(Value::as_mapping)
            .and_then(|map| map.get(Value::String(name.into())))
            .and_then(Value::as_mapping)
    };
    let cost = |map: Option<&serde_yaml::Mapping>| -> String {
        match map.and_then(|row| row.get(Value::String("cost".into()))) {
            Some(Value::Mapping(points)) => points.values().next().map(scalar).unwrap_or_default(),
            Some(other) => scalar(other),
            None => String::new(),
        }
    };
    let text = |map: Option<&serde_yaml::Mapping>, key: &str| -> String {
        map.and_then(|row| row.get(Value::String(key.into())))
            .map(scalar)
            .unwrap_or_default()
    };
    let (ask, force) = (route("ask"), route("force"));
    crate::model::KnifeRoutes {
        revealed_by: value
            .and_then(Value::as_mapping)
            .map(|map| text(Some(map), "revealed_by"))
            .unwrap_or_default(),
        ask_ability: text(ask, "ability"),
        ask_cost: cost(ask),
        force_ability: text(force, "ability"),
        force_dc: text(force, "dc"),
        force_cost: cost(force),
        force_needs_refusal: text(force, "needs_refusal") == "true",
    }
}

fn people_of(value: Option<&Value>) -> Vec<Person> {
    rows(value)
        .filter_map(|map| {
            let id = field(map, "id");
            if id.is_empty() {
                return None;
            }
            let line_map = map
                .get(Value::String("lines".into()))
                .and_then(Value::as_mapping);
            let mut line_keys: Vec<String> = crate::model::NPC_LINES
                .iter()
                .map(|key| (*key).to_string())
                .collect();
            if let Some(line_map) = line_map {
                for key in line_map.keys() {
                    let name = scalar(key);
                    if !name.is_empty() && !line_keys.iter().any(|row| row == &name) {
                        line_keys.push(name);
                    }
                }
            }
            let lines = line_keys
                .into_iter()
                .filter(|key| key != "plea_dc" && key != "knife_dc")
                .map(|key| {
                    let text = line_map
                        .and_then(|row| row.get(Value::String(key.clone())))
                        .map(scalar)
                        .unwrap_or_default();
                    (key, text)
                })
                .collect();
            Some(Person {
                id,
                name: field(map, "name"),
                template_id: field(map, "template_id"),
                personality: field(map, "personality"),
                motivations: field(map, "motivations"),
                place: field(map, "location"),
                portrait: field(map, "portrait"),
                knowledge: lines_text(map.get(Value::String("knowledge".into()))),
                relationships: lines_text(map.get(Value::String("relationships".into()))),
                sheet: character_sheet(map),
                reacts_to: id_list(map.get(Value::String("reacts_to".into()))).join(", "),
                plea_dc: line_map
                    .and_then(|row| row.get(Value::String("plea_dc".into())))
                    .map(scalar)
                    .unwrap_or_default(),
                knife_dc: line_map
                    .and_then(|row| row.get(Value::String("knife_dc".into())))
                    .map(scalar)
                    .unwrap_or_default(),
                knife: knife_routes_of(map.get(Value::String("knife".into()))),
                lines,
                sounds: {
                    let sounds = map
                        .get(Value::String("sounds".into()))
                        .and_then(Value::as_mapping);
                    crate::model::NPC_LINES
                        .iter()
                        .map(|key| ((*key).to_string(), sound_at(sounds, key)))
                        .collect()
                },
                clocks: json_list(map.get(Value::String("clocks".into()))),
            })
        })
        .collect()
}

fn character_sheet(map: &serde_yaml::Mapping) -> crate::model::CharacterSheet {
    use enedi_core::content::{SHEET_LINES, SHEET_ROWS, SHEET_TEXTS};
    let texts = SHEET_TEXTS.iter().map(|key| (*key, field(map, key)));
    let held = |key: &str| lines_text(map.get(Value::String(key.into())));
    let lists = SHEET_LINES.iter().map(|key| (*key, held(key)));
    let row = |map: &serde_yaml::Mapping| {
        let cells = map
            .iter()
            .filter_map(|(key, value)| Some((key.as_str()?, scalar(value))));
        cells.map(|(key, value)| (key.to_string(), value)).collect()
    };
    crate::model::CharacterSheet {
        words: texts
            .chain(lists)
            .filter(|(_, words)| !words.is_empty())
            .map(|(key, words)| (key.to_string(), words))
            .collect(),
        rows: SHEET_ROWS
            .iter()
            .map(|(key, _, _)| {
                let list = rows(map.get(Value::String((*key).into())));
                (key.to_string(), list.map(row).collect::<Vec<_>>())
            })
            .filter(|(_, rows)| !rows.is_empty())
            .collect(),
    }
}

fn items_of(value: Option<&Value>) -> Vec<Item> {
    rows(value)
        .filter_map(|map| {
            let id = field(map, "id");
            if id.is_empty() {
                return None;
            }
            let sounds = map
                .get(Value::String("sounds".into()))
                .and_then(Value::as_mapping);
            Some(Item {
                id,
                name: field(map, "name"),
                template_id: field(map, "template_id"),
                at: field(map, "at"),
                feature: field(map, "feature"),
                kind: {
                    let kind = field(map, "kind");
                    if kind.is_empty() {
                        "generic".into()
                    } else {
                        kind
                    }
                },
                tucked: flag(map, "tucked"),
                light: map
                    .get(Value::String("light".into()))
                    .and_then(Value::as_i64)
                    .unwrap_or(0)
                    .max(0),
                lit: map
                    .get(Value::String("lit".into()))
                    .and_then(Value::as_bool)
                    .filter(|lit| !lit),
                kindles: flag(map, "kindles"),
                note: field(map, "found"),
                text: field(map, "text"),
                journal: field(map, "journal"),
                discovers: id_list(map.get(Value::String("discovers".into()))).join(", "),
                effect: json_text(map.get(Value::String("effect".into()))),
                abilities: json_text(map.get(Value::String("abilities".into()))),
                read_sound: sound_at(sounds, "read"),
                take_sound: sound_at(sounds, "take"),
                clocks: json_list(map.get(Value::String("clocks".into()))),
            })
        })
        .collect()
}

fn facts_of(value: Option<&Value>) -> Vec<Fact> {
    rows(value)
        .filter_map(|map| {
            let id = field(map, "id");
            if id.is_empty() {
                return None;
            }
            Some(Fact {
                id,
                text: field(map, "text"),
                gm_only: field(map, "kind") == "gm_secret",
                known_by: id_list(map.get(Value::String("known_by".into()))).join(", "),
            })
        })
        .collect()
}

/// `updates: [{requires_fact, description}]` on an objective: one field of the first row.
fn first_update(map: &serde_yaml::Mapping, key: &str) -> String {
    map.get(Value::String("updates".into()))
        .and_then(Value::as_sequence)
        .and_then(|rows| rows.first())
        .and_then(Value::as_mapping)
        .map(|row| field(row, key))
        .unwrap_or_default()
}

fn aims_of(value: Option<&Value>) -> Vec<crate::model::Aim> {
    value
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(origin, row)| row.as_mapping().map(|map| (origin, map)))
        .map(|(origin, map)| crate::model::Aim {
            origin: Some(origin),
            name: field(map, "name"),
            description: field(map, "description"),
            when: {
                let when = field(map, "when");
                if when.is_empty() {
                    "start".into()
                } else {
                    when
                }
            },
            requires_fact: field(map, "requires_fact"),
            // Studio authors the first reword; later ones stay in the source.
            update_fact: first_update(map, "requires_fact"),
            update_text: first_update(map, "description"),
        })
        .filter(|aim| !aim.name.is_empty())
        .collect()
}

fn threats_of(value: Option<&Value>) -> Vec<Threat> {
    rows(value)
        .filter_map(|map| {
            let id = field(map, "id");
            if id.is_empty() {
                return None;
            }
            Some(Threat {
                id,
                name: field(map, "name"),
                trigger: field(map, "trigger"),
                note: field(map, "note"),
                place: field(map, "location"),
                enemies: json_text(map.get(Value::String("enemies".into()))),
                reward: json_text(map.get(Value::String("reward".into()))),
            })
        })
        .collect()
}

fn reactions_of(value: Option<&Value>) -> Vec<crate::model::Reaction> {
    rows(value)
        .map(|map| crate::model::Reaction {
            id: field(map, "id"),
            name: field(map, "name"),
            cost: json_text(map.get(Value::String("cost".into()))),
            defence: field(map, "defence"),
            text: field(map, "text"),
        })
        .filter(|reaction| !reaction.id.is_empty())
        .collect()
}

/// One character document as the board holds it.
pub(crate) fn sheet_of(document: &serde_json::Value) -> Sheet {
    let mut document = document.clone();
    if let Some(map) = document.as_object_mut() {
        map.entry("id").or_insert_with(|| "pc".into());
    }
    let row = serde_yaml::to_value(serde_json::json!([document])).ok();
    sheets_of(row.as_ref()).pop().unwrap_or_default()
}

fn sheets_of(value: Option<&Value>) -> Vec<Sheet> {
    rows(value)
        .filter_map(|map| {
            let id = field(map, "id");
            if id.is_empty() {
                return None;
            }
            let name = {
                let name = field(map, "name");
                if name.is_empty() { id.clone() } else { name }
            };
            Some(Sheet {
                id,
                name,
                note: sheet_note(map),
                fields: sheet_fields(map),
                dice: map
                    .get(serde_yaml::Value::String("dice".into()))
                    .and_then(|value| serde_json::to_value(value).ok())
                    .unwrap_or_else(|| serde_json::json!([])),
            })
        })
        .collect()
}

fn sheet_note(map: &serde_yaml::Mapping) -> String {
    let mut lines = Vec::new();
    for (label, key) in [
        ("HP", "hp"),
        ("Sanity", "sanity"),
        ("AC", "ac"),
        ("Luck", "luck"),
    ] {
        let value = field(map, key);
        if !value.is_empty() {
            lines.push(format!("{label} {value}"));
        }
    }
    for key in ["characteristics", "abilities", "skills"] {
        if let Some(pairs) = pairs(map.get(Value::String(key.into()))) {
            if !pairs.is_empty() {
                lines.push(pairs);
            }
        }
    }
    lines.join("\n")
}

fn pairs(value: Option<&Value>) -> Option<String> {
    let map = value?.as_mapping()?;
    let mut keys: Vec<&Value> = map.keys().collect();
    keys.sort_by(|a, b| scalar(a).cmp(&scalar(b)));
    let line = keys
        .into_iter()
        .filter_map(|key| {
            let name = scalar(key);
            let amount = scalar(map.get(key)?);
            if name.is_empty() {
                None
            } else {
                Some(format!("{name} {amount}"))
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some(line)
}

fn rows(value: Option<&Value>) -> impl Iterator<Item = &serde_yaml::Mapping> {
    value
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .filter_map(Value::as_mapping)
}

fn id_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::String(text)) => text
            .split(',')
            .map(|part| part.trim().to_string())
            .filter(|part| !part.is_empty())
            .collect(),
        Some(Value::Sequence(rows)) => rows
            .iter()
            .filter_map(|row| match row {
                Value::String(text) => Some(text.clone()),
                Value::Mapping(map) => {
                    let id = field(map, "id");
                    if id.is_empty() { None } else { Some(id) }
                }
                _ => None,
            })
            .filter(|id| !id.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn lines_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.trim().to_string(),
        _ => lines(value),
    }
}

fn json_text(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(value) => serde_json::to_string_pretty(value).unwrap_or_default(),
    }
}

fn flag(map: &serde_yaml::Mapping, key: &str) -> bool {
    match map.get(Value::String(key.into())) {
        Some(Value::Bool(value)) => *value,
        Some(Value::String(text)) => text == "true",
        _ => false,
    }
}

fn sound_at(map: Option<&serde_yaml::Mapping>, key: &str) -> Sound {
    let Some(value) = map.and_then(|row| row.get(Value::String(key.into()))) else {
        return Sound::default();
    };
    match value {
        Value::String(file) => Sound {
            file: file.clone(),
            ..Default::default()
        },
        Value::Mapping(row) => Sound {
            file: field(row, "file"),
            gain: field(row, "gain"),
        },
        _ => Sound::default(),
    }
}

fn layers_of(value: Option<&Value>) -> Vec<Layer> {
    let Some(Value::Sequence(rows)) = value else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| match row {
            Value::String(file) => Some(Layer {
                file: file.clone(),
                gain: "0.32".into(),
                ..Default::default()
            }),
            Value::Mapping(map) => {
                let gain = field(map, "gain");
                Some(Layer {
                    file: field(map, "file"),
                    gain: if gain.is_empty() { "0.32".into() } else { gain },
                    ..Default::default()
                })
            }
            _ => None,
        })
        .collect()
}

fn clock_of(value: Option<&Value>) -> Vec<ClockBeat> {
    rows(value)
        .map(|map| ClockBeat {
            after_round: field(map, "after_round"),
            verb: {
                let verb = field(map, "do");
                if verb.is_empty() { "note".into() } else { verb }
            },
            encounter: field(map, "encounter"),
            text: field(map, "text"),
            climate: field(map, "climate"),
            stinger: {
                let stinger = field(map, "stinger");
                if stinger.is_empty() {
                    field(map, "sfx")
                } else {
                    stinger
                }
            },
            chance: match map.get(Value::String("chance".into())) {
                Some(Value::Number(n)) => n.to_string(),
                Some(Value::String(text)) => text.clone(),
                _ => String::new(),
            },
            miss_text: field(map, "miss_text"),
            status: field(map, "status"),
            rounds: match map.get(Value::String("rounds".into())) {
                Some(Value::Number(n)) => n.to_string(),
                Some(Value::String(text)) => text.clone(),
                _ => String::new(),
            },
            event: field(map, "event"),
            ability: field(map, "ability"),
        })
        .collect()
}

fn json_list(value: Option<&Value>) -> Vec<serde_json::Value> {
    match value {
        Some(Value::Sequence(rows)) => rows
            .iter()
            .filter_map(|row| serde_json::to_value(yaml_to_json(row)).ok())
            .collect(),
        _ => Vec::new(),
    }
}

fn yaml_to_json(value: &Value) -> serde_json::Value {
    match value {
        Value::Null => serde_json::Value::Null,
        Value::Bool(flag) => serde_json::Value::Bool(*flag),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                serde_json::json!(i)
            } else if let Some(u) = n.as_u64() {
                serde_json::json!(u)
            } else {
                serde_json::json!(n.as_f64().unwrap_or(0.0))
            }
        }
        Value::String(text) => serde_json::Value::String(text.clone()),
        Value::Sequence(rows) => serde_json::Value::Array(rows.iter().map(yaml_to_json).collect()),
        Value::Mapping(map) => {
            let mut out = serde_json::Map::new();
            for (key, value) in map {
                let name = match key {
                    Value::String(text) => text.clone(),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(flag) => flag.to_string(),
                    _ => continue,
                };
                out.insert(name, yaml_to_json(value));
            }
            serde_json::Value::Object(out)
        }
        _ => serde_json::Value::Null,
    }
}

fn doors_of(value: Option<&Value>) -> Vec<Door> {
    rows(value)
        .filter_map(|map| {
            let to = field(map, "to");
            if to.is_empty() {
                None
            } else {
                Some(Door {
                    to,
                    locked: flag(map, "locked"),
                    template_id: field(map, "template_id"),
                    opens_with: field(map, "opens_with"),
                    opens_with_feature: field(map, "opens_with_feature"),
                    requires_fact: field(map, "requires_fact"),
                    hint: field(map, "hint"),
                    force: flag(map, "force"),
                    force_label: field(map, "force_label"),
                    force_ability: field(map, "force_ability"),
                    force_tag: field(map, "force_tag"),
                    force_dc: field(map, "force_dc"),
                    force_partial: field(map, "force_partial"),
                    force_cost_ability: field(map, "force_cost_ability"),
                    force_cost: field(map, "force_cost"),
                    force_fail: field(map, "force_fail"),
                    force_partial_line: field(map, "force_partial_line"),
                    force_success: field(map, "force_success"),
                    force_partial_damage: field(map, "force_partial_damage"),
                    force_fail_damage: field(map, "force_fail_damage"),
                })
            }
        })
        .collect()
}

/// Prefer runtime `exit_locks` (what play enforces); fall back to Studio `doors:`.
fn doors_for_place(map: &serde_yaml::Mapping) -> Vec<Door> {
    let mut doors = doors_of(map.get(Value::String("doors".into())));
    let Some(locks) = map
        .get(Value::String("exit_locks".into()))
        .and_then(Value::as_mapping)
    else {
        return doors;
    };
    for (key, value) in locks {
        let to = scalar(key);
        if to.is_empty() {
            continue;
        }
        let Some(lock) = value.as_mapping() else {
            continue;
        };
        let door = door_from_exit_lock(&to, lock);
        if let Some(row) = doors.iter_mut().find(|door| door.to == to) {
            *row = door;
        } else {
            doors.push(door);
        }
    }
    doors
}

fn door_from_exit_lock(to: &str, lock: &serde_yaml::Mapping) -> Door {
    let mut door = Door {
        to: to.to_string(),
        locked: true,
        hint: field(lock, "hint"),
        ..Door::default()
    };
    door.locked = true;
    let mut take_branch = |branch: &serde_yaml::Mapping| {
        let item = field(branch, "requires_item");
        if !item.is_empty() {
            door.opens_with = item;
        }
        let feature = field(branch, "requires_feature_open");
        if !feature.is_empty() {
            door.opens_with_feature = feature;
        }
        let fact = field(branch, "requires_fact");
        if !fact.is_empty() {
            door.requires_fact = fact;
        }
        if flag(branch, "requires_forced") {
            door.force = true;
        }
    };
    if let Some(Value::Sequence(rows)) = lock.get(Value::String("any".into())) {
        for row in rows {
            if let Some(branch) = row.as_mapping() {
                take_branch(branch);
            }
        }
    } else {
        take_branch(lock);
    }
    if let Some(force) = lock
        .get(Value::String("force".into()))
        .and_then(Value::as_mapping)
    {
        door.force = true;
        door.force_label = field(force, "label");
        if let Some(check) = force
            .get(Value::String("check".into()))
            .and_then(Value::as_mapping)
        {
            door.force_ability = field(check, "ability");
            door.force_tag = field(check, "tag");
            door.force_dc = field(check, "dc");
            door.force_partial = field(check, "partial");
        }
        if let Some(cost) = force
            .get(Value::String("cost".into()))
            .and_then(Value::as_mapping)
        {
            if let Some((key, value)) = cost.iter().next() {
                door.force_cost_ability = scalar(key);
                door.force_cost = scalar(value);
            }
        }
        if let Some(prose) = force
            .get(Value::String("prose".into()))
            .and_then(Value::as_mapping)
        {
            door.force_fail = field(prose, "fail");
            door.force_partial_line = field(prose, "partial");
            let success = field(prose, "success");
            door.force_success = if success.is_empty() {
                field(prose, "open")
            } else {
                success
            };
        }
        if let Some(effect) = force
            .get(Value::String("partial_effect".into()))
            .and_then(Value::as_mapping)
        {
            door.force_partial_damage = field(effect, "damage");
        }
        if let Some(effect) = force
            .get(Value::String("fail_effect".into()))
            .and_then(Value::as_mapping)
        {
            door.force_fail_damage = field(effect, "damage");
        }
    }
    door
}

fn sheet_fields(map: &serde_yaml::Mapping) -> Vec<SheetField> {
    let prefer = [
        "name",
        "occupation",
        "background",
        "hp",
        "max_hp",
        "ac",
        "sanity",
        "luck",
        "to_hit",
        "damage",
        "age",
    ];
    let mut keys: Vec<String> = map
        .keys()
        .map(scalar)
        .filter(|key| !key.is_empty() && key != "id" && key != "name")
        .collect();
    keys.sort_by_key(|key| {
        (
            prefer.iter().position(|row| row == key).unwrap_or(100),
            key.clone(),
        )
    });
    keys.into_iter()
        .filter_map(|key| {
            let value = map.get(Value::String(key.clone()))?;
            let (text, long) = match value {
                Value::Mapping(_) | Value::Sequence(_) => (json_text(Some(value)), true),
                other => {
                    let text = scalar(other);
                    (text.clone(), text.contains('\n') || text.len() > 80)
                }
            };
            Some(SheetField {
                key,
                value: text,
                long,
                json: !value.is_string(),
            })
        })
        .collect()
}

fn lines(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_sequence)
        .map(|rows| {
            rows.iter()
                .map(scalar)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

fn field(map: &serde_yaml::Mapping, key: &str) -> String {
    map.get(Value::String(key.into()))
        .map(scalar)
        .unwrap_or_default()
}

fn scalar(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Overlay {
        root: PathBuf,
        previous: Option<String>,
        _guard: std::sync::MutexGuard<'static, ()>,
    }

    static OVERLAY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    impl Overlay {
        fn new(name: &str) -> Self {
            let guard = OVERLAY_LOCK.lock().unwrap_or_else(|err| err.into_inner());
            let root = std::env::temp_dir().join(format!("studio-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir(&root).unwrap();
            let previous = std::env::var("DM_RULESETS").ok();
            unsafe { std::env::set_var("DM_RULESETS", &root) };
            Self {
                root,
                previous,
                _guard: guard,
            }
        }

        fn command(&self) -> Command {
            Command::new("true")
        }
    }

    impl Drop for Overlay {
        fn drop(&mut self) {
            match &self.previous {
                Some(path) => unsafe { std::env::set_var("DM_RULESETS", path) },
                None => unsafe { std::env::remove_var("DM_RULESETS") },
            }
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn engine_save_checks_revision_and_keeps_other_drafts_out_of_the_profile() {
        let overlay = Overlay::new("engine-save");
        let command = || overlay.command();
        let (_, _, kernel_catalog) = rules();
        let spec: EngineSpec =
            serde_json::from_value(kernel_catalog.templates[KernelSpec::HOST].clone()).unwrap();
        let mut working: Book = serde_json::from_value(serde_json::json!({
            "id": "studio-engine-test", "name": "Engine Sample", "family": "ember",
            "runs": false, "says": "", "chapters": [],
        }))
        .unwrap();
        let saved = save_kernel_with(&working, &spec, command).unwrap();
        assert_eq!(saved.kernels, Some(serde_json::to_value(&spec).unwrap()));
        assert_ne!(saved.runtime_status, "book_only");
        assert!(save_kernel_with(&working, &spec, command).is_err());

        working = saved;
        let rail = working
            .screens
            .rail
            .iter_mut()
            .find(|row| row.id == "play")
            .unwrap();
        let published_label = std::mem::replace(&mut rail.label, "Unsaved screen label".into());
        let published_chapters = working
            .chapters
            .iter()
            .map(|chapter| chapter.id.clone())
            .collect::<Vec<_>>();
        assert!(working.chapters.len() > 1);
        working.chapters.reverse();
        let mut next = spec;
        let EngineSpec::Pool(pool) = &mut next else {
            panic!("expected pool starter")
        };
        pool.resources[0].label = "Energy".into();
        let saved = save_kernel_with(&working, &next, command).unwrap();
        assert_eq!(saved.kernels, Some(serde_json::to_value(&next).unwrap()));
        assert_eq!(
            saved
                .screens
                .rail
                .iter()
                .find(|row| row.id == "play")
                .unwrap()
                .label,
            published_label
        );
        assert_eq!(
            saved
                .chapters
                .iter()
                .map(|chapter| chapter.id.clone())
                .collect::<Vec<_>>(),
            published_chapters
        );
        assert!(
            save_kernel_with(&working, &next, command)
                .unwrap_err()
                .contains("changed on disk")
        );
    }

    #[test]
    fn quorum_engine_save_returns_the_new_family_and_protocol_components() {
        let overlay = Overlay::new("quorum-save");
        let command = || overlay.command();
        let (_, _, kernel_catalog) = rules();
        let spec: EngineSpec =
            serde_json::from_value(kernel_catalog.templates[EngineSpec::QUORUM].clone()).unwrap();
        let draft: Book = serde_json::from_value(serde_json::json!({
            "id": "studio-quorum-test", "name": "Quorum Sample", "family": "blank",
            "runs": false, "says": "", "chapters": [],
        }))
        .unwrap();
        let published = save_rules(&draft, false).unwrap();
        let saved = save_kernel_with(&published, &spec, command).unwrap();
        assert_eq!(saved.family, "quorum");
        assert!(saved.runs && !saved.built_in);
        assert!(
            saved
                .component_catalog
                .iter()
                .any(|component| component.id == "quorum_frame")
        );
        assert!(
            !saved
                .component_catalog
                .iter()
                .any(|component| component.id == "authored_actions")
        );
        assert_eq!(saved.kernels, Some(serde_json::to_value(&spec).unwrap()));

        let mut edited_wire = saved.kernels.clone().unwrap();
        let moves = edited_wire["protocol"]["moves"].as_array_mut().unwrap();
        let index = moves.iter().position(|row| row["id"] == "propose").unwrap();
        let mut propose = moves.remove(index);
        propose["cost"]["Attention"] = 3.into();
        propose["discounts"]["scout"] = 2.into();
        moves.insert(0, propose);
        edited_wire["protocol"]["win"] = serde_json::json!({
            "min_seals": 1, "max_open_challenges": 0,
        });
        edited_wire["protocol"]["lose"] = serde_json::json!({
            "ticks_lte": 2, "drift_gte": 2,
        });
        let edited = serde_json::from_value(edited_wire.clone()).unwrap();
        let saved = save_kernel_with(&saved, &edited, command).unwrap();
        let (_, books, _) = rules();
        let book = books.iter().find(|book| book.id == saved.id).unwrap();
        assert_eq!(book.revision, saved.revision);
        assert_eq!(book.kernels.as_ref(), Some(&edited_wire));

        let mut renamed_wire = saved.kernels.clone().unwrap();
        assert!(
            renamed_wire["protocol"]["moves"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["op"].is_string())
        );
        for row in renamed_wire["protocol"]["moves"].as_array_mut().unwrap() {
            if row["id"] == "propose" {
                row["id"] = "lodge".into();
            }
        }
        let renamed = serde_json::from_value(renamed_wire.clone()).unwrap();
        let saved = save_kernel_with(&saved, &renamed, command).unwrap();
        let (_, books, _) = rules();
        let book = books.iter().find(|book| book.id == saved.id).unwrap();
        let moves = book.kernels.as_ref().unwrap()["protocol"]["moves"]
            .as_array()
            .unwrap();
        let lodge = moves.iter().find(|row| row["id"] == "lodge").unwrap();
        assert_eq!(lodge["op"], "insert_warrant");
        assert!(moves.iter().all(|row| row["id"] != "propose"));
        let preview = preview_quorum(
            &serde_json::from_value(book.kernels.clone().unwrap()).unwrap(),
            "lodge",
            "critic",
        )
        .unwrap();
        assert!(preview.blocked.is_none());
    }

    #[test]
    fn rules_shelf_loads_without_starting_the_catalog_script() {
        let _guard = OVERLAY_LOCK.lock().unwrap_or_else(|err| err.into_inner());
        unsafe { std::env::remove_var("DM_RULESETS") };
        let (_, books, catalog) = rules();
        assert!(
            books.iter().any(|book| book.id == "dicebound"),
            "{:?}",
            books.iter().map(|book| &book.id).collect::<Vec<_>>()
        );
        assert!(
            books.iter().any(|book| book.id == "ash-ledger"),
            "overlay-only books stay on the shelf"
        );
        assert!(catalog.templates.contains_key(KernelSpec::HOST));
    }

    #[test]
    fn quorum_preview_resolves_each_move_and_reports_a_blocked_move() {
        let (_, _, catalog) = rules();
        let mut wire = catalog.templates[EngineSpec::QUORUM].clone();
        let spec: QuorumKernel = serde_json::from_value(wire.clone()).unwrap();
        for action in &catalog.protocols[EngineSpec::QUORUM].moves {
            let preview = preview_quorum(&spec, action, "critic").unwrap();
            assert!(preview.blocked.is_none(), "{action}: {:?}", preview.blocked);
            assert_eq!(preview.after.ticks, preview.before.ticks - 1, "{action}");
            match action.as_str() {
                "challenge" => assert_eq!(preview.after.open_challenges, 1),
                "cite" | "revise" => {
                    assert_eq!(preview.before.open_challenges, 1);
                    assert_eq!(preview.after.open_challenges, 0);
                }
                "seal" => assert_eq!(preview.after.seals, 1),
                _ => {}
            }
        }

        wire["protocol"]["lose"]["ticks_lte"] = 5.into();
        let passage = wire["protocol"]["moves"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["id"] == "pass")
            .unwrap();
        passage["cost"]["Attention"] = 4.into();
        let spec = serde_json::from_value(wire).unwrap();
        let blocked = preview_quorum(&spec, "pass", "critic").unwrap();
        assert!(blocked.blocked.unwrap().contains("needs 4 Attention"));
        assert_eq!(blocked.before.attention, blocked.after.attention);
        assert_eq!(blocked.before.ticks, blocked.after.ticks);

        let loss = preview_quorum(&spec, "retrieve", "critic").unwrap();
        assert_eq!(loss.after.status, "lost");
        assert_eq!(loss.after.ticks, 5);
    }
}

#[cfg(test)]
#[test]
fn shelf_lists_playable_scenario_files() {
    let scenes = scenarios();
    let titles: Vec<_> = scenes.iter().map(|s| s.title.clone()).collect();
    assert!(titles.iter().any(|t| t.contains("Ember")), "{titles:?}");
    // Non-archived playable files should remain visible in the library shelf.
    assert!(scenes.len() >= 3, "{titles:?}");
}

#[cfg(test)]
#[test]
fn slipway_barrel_carries_its_unblocked_text() {
    let _older = crate::hold::older_games();
    let scene = scenarios()
        .into_iter()
        .find(|s| s.id == "minster-requiem")
        .expect("Bell's Red Requiem ships in the catalog");
    let dock = scene
        .places
        .iter()
        .find(|p| p.id == "the-dock")
        .expect("the Slipway");
    let barrel = dock
        .features
        .iter()
        .find(|f| f.id == "barrel")
        .expect("the barrel");
    assert_eq!(barrel.blocked_by, "lantern");
    assert!(
        barrel.text_unblocked.contains("where the lantern stood"),
        "{}",
        barrel.text_unblocked
    );
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn drive_pack_paths_stay_inside_the_staging_folder() {
    let root = std::path::Path::new("/tmp/enedi-drive-stage");
    assert!(contained_pack_path(root, "Maps/keep.png").is_ok());
    assert!(contained_pack_path(root, "../escape.png").is_err());
    assert!(contained_pack_path(root, "Maps/../../escape.png").is_err());
    assert!(contained_pack_path(root, "/tmp/escape.png").is_err());
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn failed_drive_copy_does_not_leave_pack_content() {
    struct FailAfter {
        left: usize,
    }
    impl Read for FailAfter {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.left == 0 {
                return Err(std::io::Error::other("copy failed"));
            }
            let n = buf.len().min(self.left);
            buf[..n].fill(b'x');
            self.left -= n;
            Ok(n)
        }
    }

    let root = std::env::temp_dir().join(format!("enedi-drive-partial-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let dest = root.join("brief.txt");
    let mut reader = FailAfter { left: 8 };
    assert!(write_complete_download(&dest, &mut reader).is_err());
    assert!(!dest.exists(), "a failed copy must not leave pack content");
    assert!(
        !partial_download_path(&dest).exists(),
        "a failed copy must not leave a partial download"
    );
    let _ = fs::remove_dir_all(&root);
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[test]
fn failed_drive_download_keeps_a_completed_file() {
    struct FailAfter {
        left: usize,
    }
    impl Read for FailAfter {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.left == 0 {
                return Err(std::io::Error::other("copy failed"));
            }
            let n = buf.len().min(self.left);
            buf[..n].fill(b'x');
            self.left -= n;
            Ok(n)
        }
    }

    let root = std::env::temp_dir().join(format!("enedi-drive-keep-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let dest = root.join("brief.txt");
    fs::write(&dest, "Lantern Ferry").unwrap();
    fs::write(partial_download_path(&dest), "trunc").unwrap();
    discard_incomplete_download(&dest);
    assert_eq!(
        fs::read_to_string(&dest).unwrap(),
        "Lantern Ferry",
        "a failed later download must not delete a completed file"
    );
    assert!(
        !partial_download_path(&dest).exists(),
        "cleanup must still remove that attempt's partial file"
    );
    let mut reader = FailAfter { left: 8 };
    assert!(write_complete_download(&dest, &mut reader).is_ok());
    assert_eq!(fs::read_to_string(&dest).unwrap(), "Lantern Ferry");
    let _ = fs::remove_dir_all(&root);
}
