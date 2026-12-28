//! Local speech to text with NVIDIA Parakeet Unified English.
//!
//! A clip is turned into 16 kHz mono WAV and run through the non-streaming
//! sherpa-onnx build of Parakeet Unified English 0.6B on this machine. The
//! weights are not in the repository. The first dictation downloads the int8
//! model unless `DM_PARAKEET_DIR` already points at the four model files.

use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

pub const MODEL_NAME: &str = "Parakeet Unified English 0.6B";
pub const MODEL_DIRNAME: &str = "sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-non-streaming";
const MODEL_URL: &str = "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-nemo-parakeet-unified-en-0.6b-int8-non-streaming.tar.bz2";
const MODEL_FILES: [&str; 4] = [
    "encoder.int8.onnx",
    "decoder.int8.onnx",
    "joiner.int8.onnx",
    "tokens.txt",
];
pub const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;
const MAX_SECONDS: u32 = 300;

type DecodeFn = fn(&[f32], i32) -> String;

static RECOGNIZER: OnceLock<Mutex<Option<sherpa_onnx::OfflineRecognizer>>> = OnceLock::new();

fn recognizer_slot() -> &'static Mutex<Option<sherpa_onnx::OfflineRecognizer>> {
    RECOGNIZER.get_or_init(|| Mutex::new(None))
}

/// Where the ONNX files live. `DM_PARAKEET_DIR` wins.
pub fn cache_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("DM_PARAKEET_DIR") {
        if !override_dir.is_empty() {
            return PathBuf::from(override_dir);
        }
    }
    default_cache()
}

fn default_cache() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(windows)]
    {
        let root = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join("AppData").join("Local"));
        return root
            .join("DungeonMaster")
            .join("parakeet")
            .join(MODEL_DIRNAME);
    }
    #[cfg(target_os = "macos")]
    {
        home.join("Library")
            .join("Caches")
            .join("DungeonMaster")
            .join("parakeet")
            .join(MODEL_DIRNAME)
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let root = std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".cache"));
        root.join("dungeonmaster")
            .join("parakeet")
            .join(MODEL_DIRNAME)
    }
}

pub fn model_ready(directory: &Path) -> bool {
    MODEL_FILES.iter().all(|name| {
        directory
            .join(name)
            .metadata()
            .map(|meta| meta.is_file() && meta.len() > 0)
            .unwrap_or(false)
    })
}

fn which(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths).find_map(|dir| {
        let candidate = dir.join(name);
        candidate.is_file().then_some(candidate)
    })
}

/// What the desk shows before it offers the microphone.
pub fn status(model_dir: Option<&Path>, fetch: bool) -> Value {
    let ffmpeg = which("ffmpeg")
        .map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default();
    let directory = model_dir.map(Path::to_path_buf).unwrap_or_else(cache_dir);
    let mut detail = format!("{MODEL_NAME} is ready.");
    let mut ready = true;
    if ffmpeg.is_empty() {
        ready = false;
        detail = "ffmpeg is required to prepare audio for Parakeet.".into();
    } else if !model_ready(&directory) {
        ready = false;
        if fetch {
            detail = format!(
                "{MODEL_NAME} is not downloaded yet. The first dictation downloads it (about 650 MB) and keeps it on this Mac or PC."
            );
        } else {
            detail = format!("Parakeet files were not found in {}.", directory.display());
        }
    }
    json!({
        "ok": ready,
        "backend": "parakeet",
        "model": MODEL_NAME,
        "model_dir": directory.to_string_lossy(),
        "ffmpeg": ffmpeg,
        "detail": detail,
    })
}

/// Transcribe a clip. `decode` injects a recognizer for tests.
pub fn transcribe_bytes(
    raw: &[u8],
    content_type: &str,
    model_dir: Option<&Path>,
    fetch: bool,
    decode: Option<DecodeFn>,
) -> Value {
    if raw.is_empty() {
        return json!({"ok": false, "error": "the recording was empty"});
    }
    if raw.len() > MAX_AUDIO_BYTES {
        return json!({"ok": false, "error": "that recording is too long (5 minutes max)"});
    }
    let started = Instant::now();
    if decode.is_none() {
        let directory = model_dir.map(Path::to_path_buf).unwrap_or_else(cache_dir);
        if !model_ready(&directory) && !fetch {
            return json!({
                "ok": false,
                "error": format!("Parakeet files were not found in {}.", directory.display()),
            });
        }
    }
    match transcribe_inner(raw, content_type, model_dir, fetch, decode) {
        Ok(text) => {
            let text = text.trim().to_string();
            if text.is_empty() {
                json!({"ok": false, "error": "Parakeet heard nothing in that recording"})
            } else {
                json!({
                    "ok": true,
                    "text": text,
                    "ms": started.elapsed().as_millis() as u64,
                })
            }
        }
        Err(error) => json!({"ok": false, "error": error}),
    }
}

fn transcribe_inner(
    raw: &[u8],
    content_type: &str,
    model_dir: Option<&Path>,
    fetch: bool,
    decode: Option<DecodeFn>,
) -> Result<String, String> {
    let work = tempfile_dir()?;
    let result = (|| {
        let wav = to_wav(raw, &work, suffix(content_type))?;
        let wave = sherpa_onnx::Wave::read(wav.to_str().unwrap_or(""))
            .ok_or_else(|| "could not read that recording (unexpected WAV layout)".to_string())?;
        if wave.samples().is_empty() {
            return Err("Parakeet heard nothing in that recording".into());
        }
        if let Some(decode) = decode {
            return Ok(decode(wave.samples(), wave.sample_rate()));
        }
        decode_parakeet(wave.samples(), wave.sample_rate(), model_dir, fetch)
    })();
    let _ = fs::remove_dir_all(&work);
    result
}

fn tempfile_dir() -> Result<PathBuf, String> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|row| row.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("enedi-voice-{}-{stamp}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|err| format!("could not read that recording ({err})"))?;
    Ok(dir)
}

fn suffix(content_type: &str) -> &'static str {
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

fn to_wav(raw: &[u8], work: &Path, suffix: &str) -> Result<PathBuf, String> {
    let source = work.join(format!("clip-src{suffix}"));
    fs::write(&source, raw).map_err(|err| format!("could not read that recording ({err})"))?;
    let wav = work.join("clip-16k.wav");
    let ffmpeg = which("ffmpeg").ok_or_else(|| "ffmpeg is not installed".to_string())?;
    let output = Command::new(ffmpeg)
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
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| format!("could not read that recording ({err})"))?;
    if !output.status.success() || !wav.is_file() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail = stderr.trim().lines().last().unwrap_or("unknown error");
        return Err(format!("could not read that recording ({tail})"));
    }
    Ok(wav)
}

fn decode_parakeet(
    samples: &[f32],
    rate: i32,
    model_dir: Option<&Path>,
    fetch: bool,
) -> Result<String, String> {
    let directory = model_dir.map(Path::to_path_buf).unwrap_or_else(cache_dir);
    if !model_ready(&directory) {
        if !fetch {
            return Err(format!(
                "Parakeet files were not found in {}.",
                directory.display()
            ));
        }
        download(&directory)?;
    }
    let mut slot = recognizer_slot()
        .lock()
        .map_err(|_| "Dictation isn't installed in this copy of Enedi.".to_string())?;
    if slot.is_none() {
        *slot = Some(create_recognizer(&directory)?);
    }
    let recognizer = slot.as_ref().expect("recognizer");
    let stream = recognizer.create_stream();
    stream.accept_waveform(rate, samples);
    recognizer.decode(&stream);
    Ok(stream
        .get_result()
        .map(|result| result.text)
        .unwrap_or_default())
}

fn create_recognizer(directory: &Path) -> Result<sherpa_onnx::OfflineRecognizer, String> {
    let threads = std::thread::available_parallelism()
        .map(|count| count.get() as i32)
        .unwrap_or(1)
        .clamp(1, 4);
    let mut config = sherpa_onnx::OfflineRecognizerConfig::default();
    config.model_config.transducer = sherpa_onnx::OfflineTransducerModelConfig {
        encoder: Some(
            directory
                .join("encoder.int8.onnx")
                .to_string_lossy()
                .into_owned(),
        ),
        decoder: Some(
            directory
                .join("decoder.int8.onnx")
                .to_string_lossy()
                .into_owned(),
        ),
        joiner: Some(
            directory
                .join("joiner.int8.onnx")
                .to_string_lossy()
                .into_owned(),
        ),
    };
    config.model_config.tokens = Some(directory.join("tokens.txt").to_string_lossy().into_owned());
    config.model_config.num_threads = threads;
    config.model_config.model_type = Some("nemo_transducer".into());
    config.model_config.provider = Some("cpu".into());
    config.decoding_method = Some("greedy_search".into());
    config.feat_config.sample_rate = 16000;
    config.feat_config.feature_dim = 80;
    sherpa_onnx::OfflineRecognizer::create(&config)
        .ok_or_else(|| "Dictation isn't installed in this copy of Enedi.".to_string())
}

fn download(directory: &Path) -> Result<(), String> {
    if let Some(parent) = directory.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("Could not download Parakeet: {err}"))?;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|row| row.as_nanos())
        .unwrap_or(0);
    let archive =
        std::env::temp_dir().join(format!("parakeet-{}-{stamp}.tar.bz2", std::process::id()));
    let staging = directory.with_file_name(format!(
        "{}.partial",
        directory
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(MODEL_DIRNAME)
    ));
    let result = (|| {
        let response = ureq::get(MODEL_URL)
            .call()
            .map_err(|err| format!("Could not download Parakeet: {err}"))?;
        let mut reader = response.into_reader();
        let mut file =
            File::create(&archive).map_err(|err| format!("Could not download Parakeet: {err}"))?;
        std::io::copy(&mut reader, &mut file)
            .map_err(|err| format!("Could not download Parakeet: {err}"))?;
        if staging.exists() {
            fs::remove_dir_all(&staging)
                .map_err(|err| format!("Could not download Parakeet: {err}"))?;
        }
        install_archive(&archive, &staging)?;
        if directory.exists() {
            fs::remove_dir_all(directory)
                .map_err(|err| format!("Could not download Parakeet: {err}"))?;
        }
        fs::rename(&staging, directory)
            .map_err(|err| format!("Could not download Parakeet: {err}"))?;
        Ok(())
    })();
    let _ = fs::remove_file(&archive);
    if staging.exists() && !model_ready(directory) {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

/// Copy the four model files out of a sherpa-onnx tar.bz2.
pub fn install_archive(archive: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|err| err.to_string())?;
    let file = File::open(archive).map_err(|err| err.to_string())?;
    let decoder = bzip2::read::BzDecoder::new(file);
    let mut bundle = tar::Archive::new(decoder);
    let mut found = Vec::new();
    for entry in bundle.entries().map_err(|err| err.to_string())? {
        let mut entry = entry.map_err(|err| err.to_string())?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let name = entry
            .path()
            .ok()
            .and_then(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .map(str::to_string)
            })
            .unwrap_or_default();
        if !MODEL_FILES.contains(&name.as_str()) || found.iter().any(|seen| seen == &name) {
            continue;
        }
        let target = dest.join(&name);
        let temporary = dest.join(format!("{name}.partial"));
        let mut out = File::create(&temporary).map_err(|err| err.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|err| err.to_string())?;
        out.flush().map_err(|err| err.to_string())?;
        fs::rename(&temporary, &target).map_err(|err| err.to_string())?;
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

/// JSON request: `{audio_b64, content_type, model_dir?, fetch?}`.
pub fn transcribe_request(request: &str) -> String {
    let body: Value = serde_json::from_str(request).unwrap_or_else(|_| json!({}));
    let audio = body.get("audio_b64").and_then(Value::as_str).unwrap_or("");
    let raw = decode_b64(audio).unwrap_or_default();
    let content_type = body
        .get("content_type")
        .and_then(Value::as_str)
        .unwrap_or("");
    let model_dir = body
        .get("model_dir")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(PathBuf::from);
    let fetch = body.get("fetch").and_then(Value::as_bool).unwrap_or(true);
    serde_json::to_string(&transcribe_bytes(
        &raw,
        content_type,
        model_dir.as_deref(),
        fetch,
        None,
    ))
    .unwrap_or_else(|_| "{\"ok\":false,\"error\":\"Parakeet could not transcribe that\"}".into())
}

fn decode_b64(text: &str) -> Result<Vec<u8>, String> {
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
    let clean: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if !clean.len().is_multiple_of(4) {
        return Err("invalid base64".into());
    }
    let mut out = Vec::new();
    for chunk in clean.chunks(4) {
        let pad = chunk.iter().filter(|byte| **byte == b'=').count();
        let n = (val(chunk[0]).ok_or("invalid base64")? as u32) << 18
            | (val(chunk[1]).ok_or("invalid base64")? as u32) << 12
            | (if chunk[2] == b'=' {
                0
            } else {
                val(chunk[2]).ok_or("invalid base64")? as u32
            }) << 6
            | (if chunk[3] == b'=' {
                0
            } else {
                val(chunk[3]).ok_or("invalid base64")? as u32
            });
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn tone() -> Vec<u8> {
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36u32 + 3200).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&16000u32.to_le_bytes());
        wav.extend_from_slice(&32000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&3200u32.to_le_bytes());
        wav.extend(std::iter::repeat_n(0u8, 3200));
        wav
    }

    #[test]
    fn empty_and_oversized_clips_are_refused() {
        let empty = transcribe_bytes(b"", "audio/wav", None, false, None);
        assert_eq!(empty["ok"], false);
        assert!(empty["error"].as_str().unwrap().contains("empty"));
        let huge = vec![1u8; MAX_AUDIO_BYTES + 1];
        let oversized = transcribe_bytes(&huge, "audio/wav", None, false, None);
        assert_eq!(oversized["ok"], false);
        assert!(oversized["error"].as_str().unwrap().contains("too long"));
    }

    #[test]
    fn a_missing_model_names_the_folder() {
        let dir = std::env::temp_dir().join(format!("enedi-voice-missing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let result = transcribe_bytes(b"RIFFfake", "audio/wav", Some(&dir), false, None);
        assert_eq!(result["ok"], false);
        let error = result["error"].as_str().unwrap_or("");
        assert!(
            error.contains("not found")
                || error.contains("ffmpeg")
                || error.contains("could not read"),
            "{result}"
        );
        let report = status(Some(&dir), false);
        assert_eq!(report["ok"], false);
    }

    #[test]
    fn a_decoded_clip_becomes_text() {
        if which("ffmpeg").is_none() {
            return;
        }
        fn decode(samples: &[f32], rate: i32) -> String {
            assert!(!samples.is_empty());
            assert_eq!(rate, 16000);
            "I pry the crate open.".into()
        }
        let result = transcribe_bytes(&tone(), "audio/wav", None, false, Some(decode));
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(result["text"], "I pry the crate open.");
        assert!(result.get("ms").is_some());
    }

    #[test]
    fn silence_is_not_a_transcript() {
        if which("ffmpeg").is_none() {
            return;
        }
        fn decode(_samples: &[f32], _rate: i32) -> String {
            "  ".into()
        }
        let result = transcribe_bytes(&tone(), "audio/wav", None, false, Some(decode));
        assert_eq!(result["ok"], false);
        assert!(result["error"].as_str().unwrap().contains("heard nothing"));
    }

    #[test]
    fn archive_install_keeps_only_the_model_files() {
        let root = std::env::temp_dir().join(format!("enedi-voice-archive-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let archive = root.join("model.tar.bz2");
        {
            let file = File::create(&archive).unwrap();
            let encoder = bzip2::write::BzEncoder::new(file, bzip2::Compression::default());
            let mut builder = tar::Builder::new(encoder);
            for name in MODEL_FILES {
                let mut header = tar::Header::new_gnu();
                header.set_size(11);
                header.set_mode(0o644);
                header.set_cksum();
                builder
                    .append_data(
                        &mut header,
                        format!("sherpa-onnx-nemo-parakeet/{name}"),
                        Cursor::new(b"model-bytes"),
                    )
                    .unwrap();
            }
            let mut header = tar::Header::new_gnu();
            header.set_size(12);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(
                    &mut header,
                    "sherpa-onnx-nemo-parakeet/readme.md",
                    Cursor::new(b"not a weight"),
                )
                .unwrap();
            builder.finish().unwrap();
        }
        let dest = root.join("out");
        install_archive(&archive, &dest).unwrap();
        assert!(model_ready(&dest));
        assert!(!dest.join("readme.md").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
