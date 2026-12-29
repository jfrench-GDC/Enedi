//! Local speech-to-text orchestration.
//!
//! Empty or oversized clips are refused. A missing model is a clear failure.
//! Decoding may be injected. This module does not send audio to a cloud
//! recogniser, and a transcript is not campaign state.

use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const MODEL_NAME: &str = "Parakeet Unified English 0.6B";
pub const MODEL_DIRNAME: &str = "sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-non-streaming";
pub const MODEL_FILES: &[&str] = &[
    "encoder.int8.onnx",
    "decoder.int8.onnx",
    "joiner.int8.onnx",
    "tokens.txt",
];
/// Some releases of the model keep the encoder's numbers in a file beside it.
/// The encoder cannot load without that file, so it is installed when present.
pub const MODEL_COMPANIONS: &[&str] = &["encoder.int8.weights"];
pub const MODEL_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-non-streaming.tar.bz2";
pub const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;
pub const MAX_SECONDS: u32 = 300;

pub fn default_cache(platform: &str, home: &str, env_json: &Value) -> PathBuf {
    let folder = Path::new("DungeonMaster")
        .join("parakeet")
        .join(MODEL_DIRNAME);
    if platform == "win32" {
        if let Some(root) = env_json
            .get("LOCALAPPDATA")
            .or_else(|| env_json.get("APPDATA"))
            .and_then(Value::as_str)
        {
            return Path::new(root).join(folder);
        }
        return Path::new(home).join("AppData").join("Local").join(folder);
    }
    if platform == "darwin" {
        return Path::new(home).join("Library").join("Caches").join(folder);
    }
    let root = env_json
        .get("XDG_CACHE_HOME")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(home).join(".cache"));
    root.join("dungeonmaster")
        .join("parakeet")
        .join(MODEL_DIRNAME)
}

pub fn model_ready(directory: &Path) -> bool {
    MODEL_FILES.iter().all(|name| {
        let path = directory.join(name);
        path.is_file() && path.metadata().map(|m| m.len() > 0).unwrap_or(false)
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn install_archive(archive: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let file = File::open(archive).map_err(|e| e.to_string())?;
    let decoder = bzip2::read::BzDecoder::new(file);
    let mut bundle = tar::Archive::new(decoder);
    let mut found = Vec::new();
    for entry in bundle.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry.path().map_err(|e| e.to_string())?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        let wanted =
            MODEL_FILES.contains(&name.as_str()) || MODEL_COMPANIONS.contains(&name.as_str());
        if !wanted || found.iter().any(|seen| seen == &name) {
            continue;
        }
        let target = dest.join(&name);
        let temporary = dest.join(format!("{name}.partial"));
        {
            let mut out = File::create(&temporary).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        }
        fs::rename(&temporary, &target).map_err(|e| e.to_string())?;
        found.push(name);
    }
    let missing: Vec<&str> = MODEL_FILES
        .iter()
        .copied()
        .filter(|name| !found.iter().any(|seen| seen == name))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "The Parakeet download did not contain {}.",
            missing.join(", ")
        ));
    }
    Ok(())
}

pub fn refuse_clip(raw: &[u8]) -> Option<String> {
    if raw.is_empty() {
        return Some("the recording was empty".into());
    }
    if raw.len() > MAX_AUDIO_BYTES {
        return Some("that recording is too long (5 minutes max)".into());
    }
    None
}

pub fn finish_transcript(text: &str) -> Value {
    let text = text.trim();
    if text.is_empty() {
        json!({"ok": false, "error": "Parakeet heard nothing in that recording"})
    } else {
        json!({"ok": true, "text": text})
    }
}

pub fn status_report(model_dir: &Path, ffmpeg: &str, decode_injected: bool, fetch: bool) -> Value {
    let mut ready = true;
    let mut detail = format!("{MODEL_NAME} is ready.");
    if ffmpeg.is_empty() {
        ready = false;
        detail = "ffmpeg is required to prepare audio for Parakeet.".into();
    } else if !decode_injected && !model_ready(model_dir) {
        ready = false;
        detail = if fetch {
            format!(
                "{MODEL_NAME} is not downloaded yet. The first dictation downloads it (about 650 MB) and keeps it on this Mac or PC."
            )
        } else {
            format!("Parakeet files were not found in {}.", model_dir.display())
        };
    }
    json!({
        "ok": ready,
        "backend": "parakeet",
        "model": MODEL_NAME,
        "model_dir": model_dir.to_string_lossy(),
        "ffmpeg": ffmpeg,
        "detail": detail,
    })
}

pub fn read_wav_samples(path: &Path) -> Result<(Vec<f32>, u32), String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    wav_samples(&bytes)
}

/// Read a 16-bit WAV as one channel of samples and its rate.
pub fn wav_samples(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("could not read that recording (unexpected WAV layout)".into());
    }
    let channels = u16::from_le_bytes([bytes[22], bytes[23]]);
    let rate = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
    let width = u16::from_le_bytes([bytes[34], bytes[35]]);
    if width != 16 || channels < 1 || rate == 0 {
        return Err("could not read that recording (unexpected WAV layout)".into());
    }
    let mut offset = 12;
    let mut data = &[][..];
    while offset + 8 <= bytes.len() {
        let chunk = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
        offset += 8;
        if chunk == b"data" {
            let end = (offset + size).min(bytes.len());
            data = &bytes[offset..end];
            break;
        }
        offset += size;
    }
    let mut pcm = Vec::new();
    for pair in data.as_chunks::<2>().0 {
        pcm.push(i16::from_le_bytes(*pair));
    }
    if channels > 1 {
        let mut mixed = Vec::new();
        for frame in pcm.chunks(channels as usize) {
            if frame.len() == channels as usize {
                let sum: i32 = frame.iter().map(|s| *s as i32).sum();
                mixed.push((sum / channels as i32) as i16);
            }
        }
        pcm = mixed;
    }
    Ok((pcm.into_iter().map(|s| s as f32 / 32768.0).collect(), rate))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn prepare_wav(raw: &[u8], content_type: &str, workdir: &Path) -> Result<PathBuf, String> {
    if let Some(error) = refuse_clip(raw) {
        return Err(error);
    }
    fs::create_dir_all(workdir).map_err(|e| e.to_string())?;
    let suffix = suffix_for(content_type);
    let source = workdir.join(format!("clip-src{suffix}"));
    fs::write(&source, raw).map_err(|e| e.to_string())?;
    let wav = workdir.join("clip-16k.wav");
    let ffmpeg = which_ffmpeg().ok_or_else(|| "ffmpeg is not installed".to_string())?;
    let output = std::process::Command::new(ffmpeg)
        .args([
            "-nostdin",
            "-y",
            "-i",
            source.to_str().unwrap_or(""),
            "-t",
            &MAX_SECONDS.to_string(),
            "-ar",
            "16000",
            "-ac",
            "1",
            "-f",
            "wav",
            wav.to_str().unwrap_or(""),
        ])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() || !wav.is_file() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail = stderr
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("unknown error");
        return Err(format!("could not read that recording ({tail})"));
    }
    Ok(wav)
}

pub fn voice_report(request: &str) -> String {
    let value: Value = serde_json::from_str(request).unwrap_or(json!({}));
    let op = value.get("op").and_then(Value::as_str).unwrap_or("");
    match op {
        "default_cache" => {
            let path = default_cache(
                value.get("platform").and_then(Value::as_str).unwrap_or(""),
                value.get("home").and_then(Value::as_str).unwrap_or(""),
                value.get("env").unwrap_or(&json!({})),
            );
            json!({"path": path.to_string_lossy()}).to_string()
        }
        "model_ready" => {
            let dir = Path::new(value.get("dir").and_then(Value::as_str).unwrap_or(""));
            json!({"ready": model_ready(dir)}).to_string()
        }
        "status" => {
            let dir = Path::new(value.get("dir").and_then(Value::as_str).unwrap_or(""));
            status_report(
                dir,
                value.get("ffmpeg").and_then(Value::as_str).unwrap_or(""),
                value
                    .get("decode_injected")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                value.get("fetch").and_then(Value::as_bool).unwrap_or(false),
            )
            .to_string()
        }
        "refuse_clip" => {
            let raw = decode_b64(value.get("data_b64").and_then(Value::as_str).unwrap_or(""));
            match refuse_clip(&raw) {
                Some(error) => json!({"ok": false, "error": error}).to_string(),
                None => json!({"ok": true}).to_string(),
            }
        }
        "finish" => {
            finish_transcript(value.get("text").and_then(Value::as_str).unwrap_or("")).to_string()
        }
        #[cfg(not(target_arch = "wasm32"))]
        "install_archive" => {
            let archive = Path::new(value.get("archive").and_then(Value::as_str).unwrap_or(""));
            let dest = Path::new(value.get("dest").and_then(Value::as_str).unwrap_or(""));
            match install_archive(archive, dest) {
                Ok(()) => json!({"ok": true, "ready": model_ready(dest)}).to_string(),
                Err(error) => json!({"ok": false, "error": error}).to_string(),
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        "prepare_wav" => {
            let raw = decode_b64(value.get("data_b64").and_then(Value::as_str).unwrap_or(""));
            let workdir = Path::new(value.get("workdir").and_then(Value::as_str).unwrap_or(""));
            let content_type = value
                .get("content_type")
                .and_then(Value::as_str)
                .unwrap_or("");
            match prepare_wav(&raw, content_type, workdir) {
                Ok(wav) => match read_wav_samples(&wav) {
                    Ok((samples, rate)) => json!({
                        "ok": true,
                        "wav": wav.to_string_lossy(),
                        "samples": samples.len(),
                        "rate": rate,
                    })
                    .to_string(),
                    Err(error) => json!({"ok": false, "error": error}).to_string(),
                },
                Err(error) => json!({"ok": false, "error": error}).to_string(),
            }
        }
        "read_wav" => {
            let path = Path::new(value.get("path").and_then(Value::as_str).unwrap_or(""));
            match read_wav_samples(path) {
                Ok((samples, rate)) => {
                    json!({"ok": true, "samples": samples, "rate": rate}).to_string()
                }
                Err(error) => json!({"ok": false, "error": error}).to_string(),
            }
        }
        _ => json!({"ok": false, "error": "unknown voice operation"}).to_string(),
    }
}

fn suffix_for(content_type: &str) -> &'static str {
    let ctype = content_type.to_ascii_lowercase();
    if ctype.contains("wav") {
        ".wav"
    } else if ctype.contains("mp4") || ctype.contains("m4a") || ctype.contains("aac") {
        ".m4a"
    } else if ctype.contains("ogg") {
        ".ogg"
    } else {
        ".webm"
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn which_ffmpeg() -> Option<String> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join("ffmpeg");
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
        let windows = dir.join("ffmpeg.exe");
        if windows.is_file() {
            return Some(windows.to_string_lossy().into_owned());
        }
    }
    None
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn windows_and_mac_keep_the_weights_in_the_user_cache() {
        let mac = default_cache("darwin", "/Users/ada", &json!({}));
        assert_eq!(
            mac,
            Path::new("/Users/ada/Library/Caches/DungeonMaster/parakeet").join(MODEL_DIRNAME)
        );
        let windows = default_cache(
            "win32",
            r"C:\Users\ada",
            &json!({"LOCALAPPDATA": r"C:\Users\ada\AppData\Local"}),
        );
        assert!(windows.ends_with(Path::new("DungeonMaster/parakeet").join(MODEL_DIRNAME)));
    }

    #[test]
    fn empty_and_oversized_clips_are_refused() {
        assert_eq!(refuse_clip(b"").as_deref(), Some("the recording was empty"));
        let big = vec![0u8; MAX_AUDIO_BYTES + 1];
        assert!(refuse_clip(&big).unwrap().contains("too long"));
    }

    #[test]
    fn silence_is_not_a_transcript() {
        let report = finish_transcript("  ");
        assert_eq!(report["ok"], false);
        assert!(report["error"].as_str().unwrap().contains("heard nothing"));
    }

    #[test]
    fn a_missing_model_names_the_folder() {
        let status = status_report(
            Path::new("/no/such/parakeet"),
            "/usr/bin/ffmpeg",
            false,
            false,
        );
        assert_eq!(status["ok"], false);
        assert!(status["detail"].as_str().unwrap().contains("not found"));
    }
}
