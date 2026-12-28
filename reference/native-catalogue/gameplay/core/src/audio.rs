//! Place loops stored beside a scenario. A name stays a single audio file.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const EXTENSIONS: &[&str] = &["ogg", "mp3", "wav", "m4a", "aac", "flac", "webm"];
const MAX_LOOP_BYTES: usize = 24 * 1024 * 1024;

pub fn safe_name(name: &str) -> Option<String> {
    let raw = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    let ext = Path::new(raw)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !EXTENSIONS.contains(&ext.as_str()) {
        return None;
    }
    let stem = Path::new(raw)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    let mut cleaned = String::new();
    for ch in stem.chars() {
        if ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' || ch == '-' {
            cleaned.push(ch);
        } else {
            cleaned.push('-');
        }
    }
    let cleaned = cleaned.trim_matches(['.', '-']);
    let cleaned: String = cleaned.chars().take(60).collect();
    if cleaned.is_empty() {
        return None;
    }
    Some(format!("{cleaned}.{ext}"))
}

pub fn content_type(name: &str) -> &'static str {
    match Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "ogg" => "audio/ogg",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "webm" => "audio/webm",
        _ => "application/octet-stream",
    }
}

pub fn audio_dir(scenario_path: &str) -> PathBuf {
    Path::new(scenario_path).with_extension("audio")
}

pub fn store_loop(scenario_path: &str, name: &str, data: &[u8]) -> Result<Value, String> {
    let safe = safe_name(name)
        .ok_or_else(|| "use an audio file: ogg, mp3, wav, m4a, aac, flac, or webm".to_string())?;
    if data.is_empty() {
        return Err("the file was empty".into());
    }
    if data.len() > MAX_LOOP_BYTES {
        return Err("that loop is too large (24 MB max)".into());
    }
    let folder = audio_dir(scenario_path);
    fs::create_dir_all(&folder).map_err(|err| err.to_string())?;
    fs::write(folder.join(&safe), data).map_err(|err| err.to_string())?;
    Ok(json!({"ok": true, "id": safe, "name": safe, "url": format!("/audio/{safe}")}))
}

pub fn resolve_loop(scenario_path: &str, name: &str) -> Option<PathBuf> {
    let safe = safe_name(name)?;
    if scenario_path.is_empty() || Path::new(scenario_path).file_name().is_none() {
        return None;
    }
    let folder = audio_dir(scenario_path).canonicalize().ok()?;
    let path = folder.join(&safe).canonicalize().ok()?;
    path.strip_prefix(&folder).ok()?;
    path.is_file().then_some(path)
}

pub fn list_loops(scenario_path: &str) -> Vec<Value> {
    if scenario_path.is_empty() || Path::new(scenario_path).file_name().is_none() {
        return Vec::new();
    }
    let folder = audio_dir(scenario_path);
    let Ok(entries) = fs::read_dir(&folder) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if path.is_file() && safe_name(name).as_deref() == Some(name) {
            found.push(json!({"id": name, "name": name}));
        }
    }
    found.sort_by(|left, right| {
        left["id"]
            .as_str()
            .unwrap_or("")
            .cmp(right["id"].as_str().unwrap_or(""))
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loop_name_stays_inside_the_audio_folder() {
        assert_eq!(
            safe_name("Slipway Fog.wav").as_deref(),
            Some("Slipway-Fog.wav")
        );
        assert_eq!(
            safe_name("../../etc/passwd.mp3").as_deref(),
            Some("passwd.mp3")
        );
        assert!(safe_name("../secrets.txt").is_none());
        assert!(safe_name("notes.pdf").is_none());
        assert!(safe_name(".wav").is_none());
    }
}
