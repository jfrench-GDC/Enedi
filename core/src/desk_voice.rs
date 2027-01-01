//! Dictation at a native table. The clip is decoded on this computer and the
//! words go back to the person who spoke. Nothing here is saved, and a
//! transcript is not a turn until that person sends it.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde_json::{json, Value};

use crate::voice;

/// Where the first download has got to.
#[derive(Clone, PartialEq)]
enum Fetch {
    Idle,
    Running,
    Failed(String),
}

static FETCH: Mutex<Fetch> = Mutex::new(Fetch::Idle);

/// Whether this copy of Enedi was built with the speech library.
pub const INSTALLED: bool = cfg!(feature = "dictation");
const NOT_INSTALLED: &str = "Dictation isn't installed in this copy of Enedi.";

pub fn status() -> Value {
    status_in(&model_dir(), chosen_dir().is_none(), INSTALLED)
}

/// Turn a clip into words. Only the host starts the model download.
pub fn transcribe(raw: &[u8], content_type: &str, gm: bool) -> Value {
    if let Some(error) = voice::refuse_clip(raw) {
        return refused(&error);
    }
    if !INSTALLED {
        return refused(NOT_INSTALLED);
    }
    let dir = model_dir();
    if !voice::model_ready(&dir) {
        if chosen_dir().is_some() {
            return refused(&format!(
                "Parakeet files were not found in {}.",
                dir.display()
            ));
        }
        if !gm {
            return refused("The host has not downloaded the dictation model yet.");
        }
        return refused(&start_download(dir));
    }
    transcribe_with(raw, content_type, |samples, rate| {
        decode(&dir, samples, rate)
    })
}

/// The words so far in a clip that is still being spoken. The desk asks again and
/// again while the person talks, and the whole recording is still decoded at the
/// end. So this never starts the download, and it gives way when the model is busy.
pub fn live_words(raw: &[u8]) -> Value {
    if !INSTALLED {
        return refused(NOT_INSTALLED);
    }
    let dir = model_dir();
    if !voice::model_ready(&dir) {
        return refused("The dictation model is not ready.");
    }
    live_words_with(raw, |samples, rate| decode_if_free(&dir, samples, rate))
}

/// The same path with the decoder passed in. It gives None when the model is busy.
fn live_words_with(
    raw: &[u8],
    decode: impl FnOnce(&[f32], u32) -> Result<Option<String>, String>,
) -> Value {
    if let Some(error) = voice::refuse_clip(raw) {
        return refused(&error);
    }
    let said = voice::wav_samples(raw).and_then(|(samples, rate)| {
        if samples.len() > rate as usize * voice::MAX_SECONDS as usize {
            return Err("that recording is too long (5 minutes max)".into());
        }
        if samples.is_empty() {
            return Ok(Some(String::new()));
        }
        decode(&samples, rate)
    });
    match said {
        Ok(Some(text)) => json!({"ok": true, "text": text.trim()}),
        Ok(None) => json!({"ok": true, "busy": true}),
        Err(error) => refused(&error),
    }
}

/// The same path with the decoder passed in, so a test needs no model.
pub fn transcribe_with(
    raw: &[u8],
    content_type: &str,
    decode: impl FnOnce(&[f32], u32) -> Result<String, String>,
) -> Value {
    if let Some(error) = voice::refuse_clip(raw) {
        return refused(&error);
    }
    let (samples, rate) = match samples_of(raw, content_type) {
        Ok(found) => found,
        Err(error) => return refused(&error),
    };
    if samples.is_empty() {
        return voice::finish_transcript("");
    }
    if samples.len() > rate as usize * voice::MAX_SECONDS as usize {
        return refused("that recording is too long (5 minutes max)");
    }
    match decode(&samples, rate) {
        Ok(text) => voice::finish_transcript(&text),
        Err(error) => refused(&error),
    }
}

fn status_in(dir: &Path, fetch: bool, installed: bool) -> Value {
    // Studio and the browser both send WAV, which needs no ffmpeg.
    let mut report = voice::status_report(dir, "built-in", false, fetch);
    report["ffmpeg"] = json!(voice::which_ffmpeg().unwrap_or_default());
    if !installed {
        report["ok"] = json!(false);
        report["detail"] = json!(NOT_INSTALLED);
        return report;
    }
    if report["ok"] != json!(true) {
        match fetch_state() {
            Fetch::Idle => {}
            Fetch::Running => report["detail"] = json!(DOWNLOADING),
            Fetch::Failed(error) => report["detail"] = json!(error),
        }
    }
    report
}

fn refused(error: &str) -> Value {
    json!({"ok": false, "error": error})
}

fn samples_of(raw: &[u8], content_type: &str) -> Result<(Vec<f32>, u32), String> {
    if let Ok(found) = voice::wav_samples(raw) {
        return Ok(found);
    }
    let work = std::env::temp_dir().join(format!(
        "enedi-voice-{}-{}",
        std::process::id(),
        crate::native_desk::fresh_id("clip")
    ));
    let found =
        voice::prepare_wav(raw, content_type, &work).and_then(|wav| voice::read_wav_samples(&wav));
    let _ = std::fs::remove_dir_all(&work);
    found
}

const DOWNLOADING: &str =
    "Downloading the dictation model (about 500 MB). Try again when it has finished.";

fn fetch_state() -> Fetch {
    FETCH.lock().unwrap_or_else(|err| err.into_inner()).clone()
}

/// Start the download once and say so. The person's clip is not kept waiting.
fn start_download(dir: PathBuf) -> String {
    let mut state = FETCH.lock().unwrap_or_else(|err| err.into_inner());
    if *state != Fetch::Running {
        *state = Fetch::Running;
        std::thread::spawn(move || {
            let agent = ureq::AgentBuilder::new().try_proxy_from_env(true).build();
            let next = match download(&agent, voice::MODEL_URL, &dir) {
                Ok(()) => Fetch::Idle,
                Err(error) => Fetch::Failed(format!("Could not download Parakeet: {error}")),
            };
            *FETCH.lock().unwrap_or_else(|err| err.into_inner()) = next;
        });
    }
    DOWNLOADING.into()
}

/// Fetch the archive and put the model in place only when it is whole.
fn download(agent: &ureq::Agent, url: &str, dir: &Path) -> Result<(), String> {
    let parent = dir.parent().ok_or("the model folder has no parent")?;
    std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    let archive = parent.join("parakeet.tar.bz2.partial");
    let staging = parent.join("parakeet.partial");
    let _ = std::fs::remove_dir_all(&staging);
    let done = (|| {
        let reply = agent.get(url).call().map_err(|err| err.to_string())?;
        let expected: Option<u64> = reply
            .header("content-length")
            .and_then(|size| size.parse().ok());
        let mut out = std::fs::File::create(&archive).map_err(|err| err.to_string())?;
        let got =
            std::io::copy(&mut reply.into_reader(), &mut out).map_err(|err| err.to_string())?;
        if expected.is_some_and(|size| size != got) {
            return Err("the download stopped early".to_string());
        }
        voice::install_archive(&archive, &staging)?;
        if dir.exists() {
            std::fs::remove_dir_all(dir).map_err(|err| err.to_string())?;
        }
        std::fs::rename(&staging, dir).map_err(|err| err.to_string())
    })();
    let _ = std::fs::remove_file(&archive);
    let _ = std::fs::remove_dir_all(&staging);
    done
}

/// The folder the person chose, which is never written to.
fn chosen_dir() -> Option<PathBuf> {
    std::env::var_os("DM_PARAKEET_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

fn model_dir() -> PathBuf {
    static CACHE: OnceLock<PathBuf> = OnceLock::new();
    chosen_dir().unwrap_or_else(|| {
        CACHE
            .get_or_init(|| {
                let platform = match std::env::consts::OS {
                    "windows" => "win32",
                    "macos" => "darwin",
                    other => other,
                };
                let home = std::env::var("HOME")
                    .or_else(|_| std::env::var("USERPROFILE"))
                    .unwrap_or_default();
                let env: serde_json::Map<String, Value> =
                    ["LOCALAPPDATA", "APPDATA", "XDG_CACHE_HOME"]
                        .into_iter()
                        .filter_map(|key| {
                            std::env::var(key)
                                .ok()
                                .map(|value| (key.into(), json!(value)))
                        })
                        .collect();
                voice::default_cache(platform, &home, &Value::Object(env))
            })
            .clone()
    })
}

#[cfg(feature = "dictation")]
type Loaded = Option<(PathBuf, sherpa_onnx::OfflineRecognizer)>;

/// The one model in memory. It decodes one clip at a time.
#[cfg(feature = "dictation")]
static LOADED: Mutex<Loaded> = Mutex::new(None);

#[cfg(feature = "dictation")]
fn decode(dir: &Path, samples: &[f32], rate: u32) -> Result<String, String> {
    let mut loaded = LOADED.lock().unwrap_or_else(|err| err.into_inner());
    decode_with(&mut loaded, dir, samples, rate)
}

/// Decode now, or give None while another clip is being decoded.
#[cfg(feature = "dictation")]
fn decode_if_free(dir: &Path, samples: &[f32], rate: u32) -> Result<Option<String>, String> {
    let mut loaded = match LOADED.try_lock() {
        Ok(loaded) => loaded,
        Err(std::sync::TryLockError::Poisoned(err)) => err.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return Ok(None),
    };
    decode_with(&mut loaded, dir, samples, rate).map(Some)
}

#[cfg(feature = "dictation")]
fn decode_with(
    loaded: &mut Loaded,
    dir: &Path,
    samples: &[f32],
    rate: u32,
) -> Result<String, String> {
    use sherpa_onnx::{OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig};

    if loaded.as_ref().is_none_or(|(from, _)| from != dir) {
        let file = |name: &str| Some(dir.join(name).to_string_lossy().into_owned());
        let mut config = OfflineRecognizerConfig {
            decoding_method: Some("greedy_search".into()),
            ..Default::default()
        };
        config.model_config.transducer = OfflineTransducerModelConfig {
            encoder: file("encoder.int8.onnx"),
            decoder: file("decoder.int8.onnx"),
            joiner: file("joiner.int8.onnx"),
        };
        config.model_config.tokens = file("tokens.txt");
        config.model_config.model_type = Some("nemo_transducer".into());
        config.model_config.provider = Some("cpu".into());
        config.model_config.num_threads =
            std::thread::available_parallelism().map_or(1, |count| count.get().min(4)) as i32;
        let model = OfflineRecognizer::create(&config).ok_or_else(|| {
            format!(
                "Parakeet could not start from {}. Delete that folder to download it again.",
                dir.display()
            )
        })?;
        *loaded = Some((dir.to_path_buf(), model));
    }
    let (_, model) = loaded.as_ref().expect("the model was just loaded");
    let stream = model.create_stream();
    stream.accept_waveform(rate as i32, samples);
    model.decode(&stream);
    stream
        .get_result()
        .map(|result| result.text)
        .ok_or_else(|| "Parakeet could not transcribe that recording.".into())
}

#[cfg(not(feature = "dictation"))]
fn decode(_dir: &Path, _samples: &[f32], _rate: u32) -> Result<String, String> {
    Err(NOT_INSTALLED.into())
}

#[cfg(not(feature = "dictation"))]
fn decode_if_free(_dir: &Path, _samples: &[f32], _rate: u32) -> Result<Option<String>, String> {
    Err(NOT_INSTALLED.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn wav(samples: &[i16]) -> Vec<u8> {
        let size = (samples.len() * 2) as u32;
        let mut out = b"RIFF".to_vec();
        out.extend((36 + size).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(16000u32.to_le_bytes());
        out.extend(32000u32.to_le_bytes());
        out.extend(2u16.to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend(size.to_le_bytes());
        out.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
        out
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("enedi-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Serve one reply that claims `length` bytes and sends `body`.
    fn serve_once(body: Vec<u8>, length: usize) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0u8; 2048]);
            let head =
                format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        });
        format!("http://{addr}/model.tar.bz2")
    }

    fn model_archive() -> Vec<u8> {
        let mut bundle = tar::Builder::new(bzip2::write::BzEncoder::new(
            Vec::new(),
            bzip2::Compression::fast(),
        ));
        for name in voice::MODEL_FILES.iter().chain(voice::MODEL_COMPANIONS) {
            let mut head = tar::Header::new_gnu();
            head.set_size(name.len() as u64);
            head.set_mode(0o600);
            head.set_cksum();
            bundle
                .append_data(&mut head, format!("model/{name}"), name.as_bytes())
                .unwrap();
        }
        bundle.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn a_wav_clip_is_decoded_without_ffmpeg_and_silence_is_not_a_line() {
        let clip = wav(&[1000; 1600]);
        let said = transcribe_with(&clip, "audio/wav", |samples, rate| {
            assert_eq!((samples.len(), rate), (1600, 16000));
            Ok(" I open the door. ".into())
        });
        assert_eq!(said, json!({"ok": true, "text": "I open the door."}));
        assert_eq!(
            transcribe_with(&clip, "audio/wav", |_, _| Ok("  ".into()))["ok"],
            false
        );
        assert_eq!(
            transcribe_with(&clip, "audio/wav", |_, _| Err("the model failed".into())),
            json!({"ok": false, "error": "the model failed"})
        );
        for bad in [Vec::new(), wav(&[]), b"not a recording".to_vec()] {
            let said = transcribe_with(&bad, "audio/wav", |_, _| panic!("nothing to decode"));
            assert_eq!(said["ok"], false, "{said}");
        }
    }

    #[test]
    fn live_words_may_be_none_yet_and_give_way_to_a_busy_model() {
        let clip = wav(&[1000; 1600]);
        let heard = |text: &str| live_words_with(&clip, |_, _| Ok(Some(text.into())));
        assert_eq!(heard(" I open "), json!({"ok": true, "text": "I open"}));
        assert_eq!(heard(" "), json!({"ok": true, "text": ""}));
        assert_eq!(
            live_words_with(&clip, |_, _| Ok(None)),
            json!({"ok": true, "busy": true})
        );
        assert_eq!(
            live_words_with(&clip, |_, _| Err("the model failed".into())),
            json!({"ok": false, "error": "the model failed"})
        );
        for bad in [Vec::new(), b"not a recording".to_vec()] {
            assert_eq!(live_words_with(&bad, |_, _| panic!())["ok"], false);
        }
    }

    #[test]
    fn a_whole_download_is_installed_and_a_broken_one_leaves_nothing() {
        let root = scratch("voice-download");
        let dir = root.join("parakeet");
        let archive = model_archive();
        let size = archive.len();

        let url = serve_once(archive[..size / 2].to_vec(), size);
        assert!(download(&ureq::Agent::new(), &url, &dir).is_err());
        assert!(!dir.exists());
        assert_eq!(
            std::fs::read_dir(&root).unwrap().count(),
            0,
            "no partial file is left"
        );

        download(&ureq::Agent::new(), &serve_once(archive, size), &dir).unwrap();
        assert!(voice::model_ready(&dir));
        assert!(
            dir.join("encoder.int8.weights").is_file(),
            "the encoder needs its weights"
        );
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn status_says_what_is_missing() {
        let dir = scratch("voice-status");
        assert_eq!(status_in(&dir, false, false)["detail"], NOT_INSTALLED);
        let missing = status_in(&dir, false, true);
        assert_eq!(missing["ok"], false);
        assert!(missing["detail"]
            .as_str()
            .unwrap()
            .contains("were not found"));
        for name in voice::MODEL_FILES {
            std::fs::write(dir.join(name), "model").unwrap();
        }
        assert_eq!(status_in(&dir, false, true)["ok"], true);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Needs the real model, so it runs only where DM_PARAKEET_DIR and
    /// ENEDI_VOICE_CLIP name one and a spoken clip.
    #[cfg(feature = "dictation")]
    #[test]
    fn the_real_model_hears_a_spoken_clip() {
        let (Ok(_), Ok(clip)) = (
            std::env::var("DM_PARAKEET_DIR"),
            std::env::var("ENEDI_VOICE_CLIP"),
        ) else {
            eprintln!("not run: no model or clip was named");
            return;
        };
        let said = transcribe(&std::fs::read(clip).unwrap(), "audio/wav", false);
        assert_eq!(said["ok"], true, "{said}");
        eprintln!("heard: {said}");
    }

    /// Needs the real model and a clip, like the test above. It asks for the words
    /// after each half second of speech, as a desk does.
    #[cfg(feature = "dictation")]
    #[test]
    fn the_real_model_writes_words_while_a_clip_is_spoken() {
        let (Ok(_), Ok(clip)) = (
            std::env::var("DM_PARAKEET_DIR"),
            std::env::var("ENEDI_VOICE_CLIP"),
        ) else {
            eprintln!("not run: no model or clip was named");
            return;
        };
        let clip = std::fs::read(clip).unwrap();
        let (samples, rate) = voice::wav_samples(&clip).unwrap();
        let pcm: Vec<i16> = samples.iter().map(|s| (s * 32767.0) as i16).collect();
        let whole = transcribe(&clip, "audio/wav", false);
        let mut grew = 0;
        let mut last = String::new();
        for end in (1..)
            .map(|n| n * rate as usize / 2)
            .take_while(|n| *n < pcm.len())
        {
            let start = std::time::Instant::now();
            let said = live_words(&crate::wav::encode(rate, &pcm[..end]));
            let text = said["text"]
                .as_str()
                .expect("words, or none yet")
                .to_string();
            eprintln!(
                "{:.1}s {:?} {text}",
                end as f32 / rate as f32,
                start.elapsed()
            );
            grew += usize::from(text.len() > last.len());
            last = text;
        }
        assert!(grew >= 3, "the words grew only {grew} times");
        let first = |text: &str| text.split_whitespace().next().map(str::to_lowercase);
        assert_eq!(first(&last), first(whole["text"].as_str().unwrap()));
    }
}
