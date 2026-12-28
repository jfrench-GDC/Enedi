//! Place loops and portraits stored beside a scenario file.
//!
//! A request names a single safe filename. A path, a parent folder, or an
//! unknown extension is refused. Bytes are copied only after that check.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const MAX_LOOP_BYTES: usize = 24 * 1024 * 1024;
pub const MAX_PORTRAIT_BYTES: usize = 8 * 1024 * 1024;

const AUDIO_EXT: &[(&str, &str)] = &[
    (".ogg", "audio/ogg"),
    (".mp3", "audio/mpeg"),
    (".wav", "audio/wav"),
    (".m4a", "audio/mp4"),
    (".aac", "audio/aac"),
    (".flac", "audio/flac"),
    (".webm", "audio/webm"),
];

const IMAGE_EXT: &[(&str, &str)] = &[
    (".png", "image/png"),
    (".jpg", "image/jpeg"),
    (".jpeg", "image/jpeg"),
    (".webp", "image/webp"),
    (".gif", "image/gif"),
];

pub fn audio_safe_name(name: &str) -> Option<String> {
    safe_name(name, AUDIO_EXT)
}

pub fn portrait_safe_name(name: &str) -> Option<String> {
    safe_name(name, IMAGE_EXT)
}

pub fn audio_content_type(name: &str) -> &'static str {
    content_type(name, AUDIO_EXT)
}

pub fn portrait_content_type(name: &str) -> &'static str {
    content_type(name, IMAGE_EXT)
}

pub fn audio_dir(scenario_path: &str) -> PathBuf {
    Path::new(scenario_path).with_extension("audio")
}

pub fn portraits_dir(scenario_path: &str) -> PathBuf {
    Path::new(scenario_path).with_extension("portraits")
}

pub fn store_loop(scenario_path: &str, name: &str, data: &[u8]) -> Result<Value, String> {
    store_file(
        scenario_path,
        name,
        data,
        StoreKind {
            max_bytes: MAX_LOOP_BYTES,
            folder: audio_dir(scenario_path),
            url_prefix: "/audio/",
            bad_name: "use an audio file: ogg, mp3, wav, m4a, aac, flac, or webm",
            too_large: "that loop is too large (24 MB max)",
            audio: true,
        },
    )
}

pub fn store_portrait(scenario_path: &str, name: &str, data: &[u8]) -> Result<Value, String> {
    store_file(
        scenario_path,
        name,
        data,
        StoreKind {
            max_bytes: MAX_PORTRAIT_BYTES,
            folder: portraits_dir(scenario_path),
            url_prefix: "/portrait/",
            bad_name: "use an image file: png, jpg, jpeg, webp, or gif",
            too_large: "that portrait is too large (8 MB max)",
            audio: false,
        },
    )
}

pub fn resolve_loop(scenario_path: &str, name: &str) -> Option<PathBuf> {
    resolve_file(scenario_path, name, audio_dir(scenario_path), true)
}

pub fn resolve_portrait(scenario_path: &str, name: &str) -> Option<PathBuf> {
    resolve_file(scenario_path, name, portraits_dir(scenario_path), false)
}

pub fn list_loops(scenario_path: &str) -> Vec<Value> {
    list_files(scenario_path, audio_dir(scenario_path), false)
}

pub fn list_portraits(scenario_path: &str) -> Vec<Value> {
    list_files(scenario_path, portraits_dir(scenario_path), true)
}

pub fn media_report(request: &str) -> String {
    let value: Value = serde_json::from_str(request).unwrap_or(json!({}));
    let op = value.get("op").and_then(Value::as_str).unwrap_or("");
    let path = value.get("path").and_then(Value::as_str).unwrap_or("");
    let name = value.get("name").and_then(Value::as_str).unwrap_or("");
    match op {
        "audio_safe_name" => json!({"name": audio_safe_name(name)}).to_string(),
        "portrait_safe_name" => json!({"name": portrait_safe_name(name)}).to_string(),
        "audio_content_type" => json!({"content_type": audio_content_type(name)}).to_string(),
        "portrait_content_type" => json!({"content_type": portrait_content_type(name)}).to_string(),
        "store_loop" => {
            let data = decode_bytes(&value);
            match store_loop(path, name, &data) {
                Ok(saved) => saved.to_string(),
                Err(error) => json!({"ok": false, "error": error}).to_string(),
            }
        }
        "store_portrait" => {
            let data = decode_bytes(&value);
            match store_portrait(path, name, &data) {
                Ok(saved) => saved.to_string(),
                Err(error) => json!({"ok": false, "error": error}).to_string(),
            }
        }
        "resolve_loop" => json!({
            "path": resolve_loop(path, name).map(|p| p.to_string_lossy().into_owned()),
        })
        .to_string(),
        "resolve_portrait" => json!({
            "path": resolve_portrait(path, name).map(|p| p.to_string_lossy().into_owned()),
        })
        .to_string(),
        "list_loops" => json!({"files": list_loops(path)}).to_string(),
        "list_portraits" => json!({"files": list_portraits(path)}).to_string(),
        _ => json!({"ok": false, "error": "unknown media operation"}).to_string(),
    }
}

fn decode_bytes(value: &Value) -> Vec<u8> {
    if let Some(text) = value.get("data_b64").and_then(Value::as_str) {
        return decode_b64(text);
    }
    value
        .get("data")
        .and_then(Value::as_str)
        .unwrap_or("")
        .as_bytes()
        .to_vec()
}

fn decode_b64(text: &str) -> Vec<u8> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes: Vec<u8> = text
        .bytes()
        .filter(|b| *b != b'=' && !b.is_ascii_whitespace())
        .collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let a = val(bytes[i]).unwrap_or(0);
        let b = bytes.get(i + 1).copied().and_then(val).unwrap_or(0);
        let c = bytes.get(i + 2).copied().and_then(val);
        let d = bytes.get(i + 3).copied().and_then(val);
        out.push((a << 2) | (b >> 4));
        if let Some(c) = c {
            out.push((b << 4) | (c >> 2));
            if let Some(d) = d {
                out.push((c << 6) | d);
            }
        }
        i += 4;
    }
    out
}

fn safe_name(name: &str, allowed: &[(&str, &str)]) -> Option<String> {
    let raw = name.replace('\\', "/");
    let file = raw.rsplit('/').next().unwrap_or("").trim();
    let path = Path::new(file);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_ascii_lowercase()))?;
    if !allowed.iter().any(|(known, _)| *known == ext) {
        return None;
    }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let mut cleaned = String::new();
    let mut gap = false;
    for ch in stem.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
            if gap && !cleaned.is_empty() {
                cleaned.push('-');
            }
            gap = false;
            cleaned.push(ch);
        } else {
            gap = true;
        }
    }
    let cleaned = cleaned.trim_matches(|c| c == '.' || c == '-');
    let clipped: String = cleaned.chars().take(60).collect();
    if clipped.is_empty() {
        return None;
    }
    Some(format!("{clipped}{ext}"))
}

fn content_type(name: &str, allowed: &[(&'static str, &'static str)]) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_ascii_lowercase()))
        .unwrap_or_default();
    allowed
        .iter()
        .find(|(known, _)| *known == ext)
        .map(|(_, mime)| *mime)
        .unwrap_or("application/octet-stream")
}

struct StoreKind {
    max_bytes: usize,
    folder: PathBuf,
    url_prefix: &'static str,
    bad_name: &'static str,
    too_large: &'static str,
    audio: bool,
}

fn store_file(
    scenario_path: &str,
    name: &str,
    data: &[u8],
    kind: StoreKind,
) -> Result<Value, String> {
    let safe = if kind.audio {
        audio_safe_name(name)
    } else {
        portrait_safe_name(name)
    };
    let Some(safe) = safe else {
        return Err(kind.bad_name.to_string());
    };
    if data.is_empty() {
        return Err("the file was empty".into());
    }
    if data.len() > kind.max_bytes {
        return Err(kind.too_large.to_string());
    }
    if scenario_path.is_empty() || Path::new(scenario_path).file_name().is_none() {
        return Err("a scenario filename is required".into());
    }
    fs::create_dir_all(&kind.folder).map_err(|e| e.to_string())?;
    fs::write(kind.folder.join(&safe), data).map_err(|e| e.to_string())?;
    Ok(json!({"ok": true, "id": safe, "name": safe, "url": format!("{}{safe}", kind.url_prefix)}))
}

fn resolve_file(scenario_path: &str, name: &str, folder: PathBuf, audio: bool) -> Option<PathBuf> {
    if scenario_path.is_empty() || Path::new(scenario_path).file_name().is_none() {
        return None;
    }
    let safe = if audio {
        audio_safe_name(name)?
    } else {
        portrait_safe_name(name)?
    };
    let folder = folder.canonicalize().ok()?;
    let path = folder.join(&safe);
    let resolved = path.canonicalize().ok()?;
    if !resolved.starts_with(&folder) {
        return None;
    }
    if resolved.is_file() {
        Some(resolved)
    } else {
        None
    }
}

fn list_files(scenario_path: &str, folder: PathBuf, portraits: bool) -> Vec<Value> {
    if scenario_path.is_empty() || Path::new(scenario_path).file_name().is_none() {
        return vec![];
    }
    let Ok(entries) = fs::read_dir(&folder) else {
        return vec![];
    };
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let safe = if portraits {
                portrait_safe_name(&name)
            } else {
                audio_safe_name(&name)
            }?;
            if portraits || safe == name {
                Some(safe)
            } else {
                None
            }
        })
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            if portraits {
                json!({"id": name, "name": name, "url": format!("/portrait/{name}")})
            } else {
                json!({"id": name, "name": name})
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_loop_name_stays_inside_the_audio_folder() {
        assert_eq!(
            audio_safe_name("Slipway Fog.wav").as_deref(),
            Some("Slipway-Fog.wav")
        );
        assert_eq!(
            audio_safe_name("../../etc/passwd.mp3").as_deref(),
            Some("passwd.mp3")
        );
        assert!(audio_safe_name("../secrets.txt").is_none());
        assert!(audio_safe_name("notes.pdf").is_none());
        assert!(audio_safe_name(".wav").is_none());
        assert_eq!(
            audio_safe_name("Bell (loop).ogg").as_deref(),
            Some("Bell-loop.ogg")
        );
        assert_eq!(
            portrait_safe_name("Mara (dock).png").as_deref(),
            Some("Mara-dock.png")
        );
    }

    #[test]
    fn a_stored_loop_is_the_file_the_location_names() {
        let dir = std::env::temp_dir().join(format!("enedi-media-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let scenario = dir.join("scene.yaml");
        fs::write(&scenario, "id: scene\n").unwrap();
        let path = scenario.to_string_lossy();
        let saved = store_loop(&path, "The Bell.ogg", b"OggSfake").unwrap();
        assert_eq!(saved["id"], "The-Bell.ogg");
        let found = resolve_loop(&path, "../The-Bell.ogg").unwrap();
        assert_eq!(fs::read(found).unwrap(), b"OggSfake");
        assert!(resolve_loop(&path, "../../etc/passwd").is_none());
        assert_eq!(list_loops(&path)[0]["id"], "The-Bell.ogg");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_audio_without_a_scenario_filename() {
        assert!(resolve_loop("", "footsteps-wood.mp3").is_none());
        assert!(list_loops("").is_empty());
        assert!(resolve_loop(".", "footsteps-wood.mp3").is_none());
    }
}
