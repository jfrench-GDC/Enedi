//! The pictures, sounds and papers beside a scenario.
//!
//! `quay.yaml` keeps its pictures in `quay.art` and its loops in `quay.audio`.
//! Studio on the desktop reads those folders itself. This module gives a page
//! the same folders: what is there, one file at a time, and the three ways a
//! page may change them. A path is always `quay.art/pier.png`, so nothing
//! outside a scenario's own folders can be named.

use crate::scenario_file::{replace_all, SHELVES};
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const MAX_BYTES: usize = 24 * 1024 * 1024;

const PICTURES: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];
const SOUNDS: &[&str] = &["ogg", "mp3", "wav", "m4a", "aac", "flac", "webm"];
const PAPERS: &[&str] = &["pdf", "txt", "md", "html", "png", "jpg", "jpeg", "webp"];
/// Loop points and playlists, beside the sounds they describe.
const NOTES: &[&str] = &[".loop.json", ".playlist.json"];
/// Files that belong to the shared library, not to a scenario.
const LIBRARY: &str = "library";

const DOWNLOAD: &str = "application/octet-stream";
const NOT_THERE: &str = "That file is not in the library.";
const NOT_ALLOWED: &str = "That file name is not allowed.";

/// Every file on every shelf, with a mark that changes when the file does, and
/// the words of the notes among them.
pub fn index(root: &Path) -> Value {
    let mut files = Map::new();
    let mut notes = Map::new();
    let folders = fs::read_dir(root).into_iter().flatten().flatten();
    for folder in folders.filter_map(|entry| entry.file_name().into_string().ok()) {
        let mut dirs = vec![folder.clone()];
        if folder == "library.art" {
            dirs.push(format!("{folder}/rulesets"));
        }
        for dir in dirs {
            for entry in fs::read_dir(root.join(&dir))
                .into_iter()
                .flatten()
                .flatten()
            {
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let path = format!("{dir}/{name}");
                let Ok(found) = find(root, &path) else {
                    continue;
                };
                if is_note(&name) {
                    if let Ok(words) = fs::read_to_string(&found) {
                        notes.insert(path.clone(), json!(words));
                    }
                }
                files.insert(path, json!(mark(&found)));
            }
        }
    }
    json!({ "files": files, "notes": notes })
}

/// The file on disk that `path` names.
pub fn find(root: &Path, path: &str) -> Result<PathBuf, String> {
    let found = place(root, path)?;
    if found.is_file() && inside(root, &found) {
        Ok(found)
    } else {
        Err(NOT_THERE.into())
    }
}

/// Whether `path` still lies in the library once links are followed.
fn inside(root: &Path, path: &Path) -> bool {
    match (root.canonicalize(), path.canonicalize()) {
        (Ok(root), Ok(path)) => path.starts_with(root),
        _ => false,
    }
}

/// How a page may use the file. A paper can hold a script, so it is only ever
/// something to download.
fn content_type(path: &Path) -> &'static str {
    let ext = extension(
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(""),
    );
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "ogg" => "audio/ogg",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" | "aac" => "audio/mp4",
        "flac" => "audio/flac",
        "webm" => "audio/webm",
        _ => DOWNLOAD,
    }
}

/// What a host answers when a page asks for a file.
#[derive(Debug)]
pub struct Part {
    pub status: u16,
    pub content_type: &'static str,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// The file at `path`, or the part of it that a `Range` header names: a player
/// asks for one to seek inside a sound.
pub fn part(root: &Path, path: &str, range: &str) -> Result<Part, String> {
    let found = find(root, path)?;
    let mut body = fs::read(&found).map_err(|err| err.to_string())?;
    let content_type = content_type(&found);
    let mut headers = vec![
        ("Accept-Ranges", "bytes".to_string()),
        ("X-Content-Type-Options", "nosniff".into()),
        ("Cache-Control", "private, max-age=300".into()),
    ];
    if content_type == DOWNLOAD {
        headers.push(("Content-Disposition", "attachment".into()));
    }
    let size = body.len();
    let status = match byte_range(range, size) {
        None => 200,
        Some(Some((from, to))) => {
            body = body[from..=to].to_vec();
            headers.push(("Content-Range", format!("bytes {from}-{to}/{size}")));
            206
        }
        Some(None) => {
            body.clear();
            headers.push(("Content-Range", format!("bytes */{size}")));
            416
        }
    };
    Ok(Part {
        status,
        content_type,
        headers: headers
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect(),
        body,
    })
}

/// The part of a `size` byte file that a `Range` header asks for. `None` means
/// the whole file, and `Some(None)` a part the file does not have.
fn byte_range(header: &str, size: usize) -> Option<Option<(usize, usize)>> {
    let (from, to) = header.trim().strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1);
    let part = if from.is_empty() {
        let tail: usize = to.parse().ok()?;
        last.filter(|_| tail > 0)
            .map(|last| (size.saturating_sub(tail), last))
    } else {
        let from: usize = from.parse().ok()?;
        let to = if to.is_empty() {
            usize::MAX
        } else {
            to.parse().ok()?
        };
        last.map(|last| (from, to.min(last)))
    };
    Some(part.filter(|(from, to)| from <= to))
}

/// Put `bytes` at `path`, replacing the file that was there.
pub fn save(root: &Path, path: &str, bytes: &[u8]) -> Result<Value, String> {
    let to = writable(root, path)?;
    if bytes.is_empty() {
        return Err("The file was empty.".into());
    }
    if bytes.len() > MAX_BYTES {
        return Err("That file is too large (24 MB max).".into());
    }
    if is_note(path) && !serde_json::from_slice::<Value>(bytes).is_ok_and(|note| note.is_object()) {
        return Err("That note is not readable JSON. Nothing was saved.".into());
    }
    let folder = to.parent().ok_or(NOT_ALLOWED)?;
    fs::create_dir_all(folder).map_err(|err| err.to_string())?;
    if !inside(root, folder) {
        return Err(NOT_ALLOWED.into());
    }
    replace_all(&[(to.clone(), bytes)])?;
    Ok(json!({"ok": true, "path": path, "mark": mark(&to)}))
}

/// Copy a file from one shelf to another. `body` names `from` and `to`.
pub fn copy(root: &Path, body: &Value) -> Result<Value, String> {
    let from = find(root, body["from"].as_str().unwrap_or(""))?;
    let bytes = fs::read(from).map_err(|err| err.to_string())?;
    save(root, body["to"].as_str().unwrap_or(""), &bytes)
}

/// Remove the file `body` names as `path`, and the loop points saved with it.
pub fn remove(root: &Path, body: &Value) -> Result<Value, String> {
    let path = find(root, body["path"].as_str().unwrap_or(""))?;
    fs::remove_file(&path).map_err(|err| err.to_string())?;
    let sound = extension(body["path"].as_str().unwrap_or(""));
    if SOUNDS.contains(&sound.as_str()) {
        let _ = fs::remove_file(path.with_extension("loop.json"));
    }
    Ok(json!({"ok": true}))
}

/// A new file needs a scenario to belong to and a name every system can hold.
fn writable(root: &Path, path: &str) -> Result<PathBuf, String> {
    let to = place(root, path)?;
    let (folder, name) = path.rsplit_once('/').ok_or(NOT_ALLOWED)?;
    let plain = name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte));
    if !plain || name.len() > 96 {
        return Err(NOT_ALLOWED.into());
    }
    let owner = folder.split('.').next().unwrap_or("");
    let owned = owner == LIBRARY
        || ["yaml", "yml"]
            .iter()
            .any(|ext| root.join(format!("{owner}.{ext}")).is_file());
    if !owned {
        return Err("Save the scenario before adding files to it.".into());
    }
    Ok(to)
}

fn place(root: &Path, path: &str) -> Result<PathBuf, String> {
    let mut parts = path.split('/');
    let (folder, second, third) = (parts.next(), parts.next(), parts.next());
    let (folder, nested, name) = match (folder, second, third, parts.next()) {
        (Some(folder), Some(name), None, _) => (folder, false, name),
        (Some("library.art"), Some("rulesets"), Some(name), None) => ("library.art", true, name),
        _ => return Err(NOT_ALLOWED.into()),
    };
    let plain = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && !part.contains(['\\', '|', ':'])
            && !part.contains(char::is_control)
    };
    let (owner, shelf) = folder.rsplit_once('.').ok_or(NOT_ALLOWED)?;
    let known = match shelf {
        "audio" => SOUNDS.contains(&extension(name).as_str()) || is_note(name),
        "docs" => PAPERS.contains(&extension(name).as_str()),
        shelf => SHELVES.contains(&shelf) && PICTURES.contains(&extension(name).as_str()),
    };
    if !known || !plain(owner) || !plain(name) {
        return Err(NOT_ALLOWED.into());
    }
    let mut to = root.join(folder);
    if nested {
        to.push("rulesets");
    }
    Ok(to.join(name))
}

fn is_note(name: &str) -> bool {
    NOTES.iter().any(|ending| name.ends_with(ending))
}

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default()
}

fn mark(path: &Path) -> String {
    let Ok(about) = path.metadata() else {
        return String::new();
    };
    let when = about
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |time| time.as_millis());
    format!("{:x}-{when:x}", about.len())
}
