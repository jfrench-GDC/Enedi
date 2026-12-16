//! Loops stored beside a scenario, in the same folder the play desk reads.
//!
//! `nightmare_dicebound.yaml` keeps its files in `nightmare_dicebound.audio`.
//! Loop start, loop end, and crossfade live in `<stem>.loop.json` beside each file.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

const EXTENSIONS: &[&str] = &["ogg", "mp3", "wav", "m4a", "aac", "flac", "webm"];
const MAX_BYTES: u64 = 24 * 1024 * 1024;

pub fn folder(scenario_file: &str) -> Option<PathBuf> {
    beside(scenario_file, "audio")
}

pub fn portraits(scenario_file: &str) -> Option<PathBuf> {
    beside(scenario_file, "portraits")
}

pub fn beside_kind(scenario_file: &str, extension: &str) -> Option<PathBuf> {
    beside(scenario_file, extension)
}

/// Resolve `owner.yaml|name.jpg` from `*.art`, `*.art/rulesets`, then `*.portraits`.
pub fn picture_path(owner: &str, name: &str) -> Option<PathBuf> {
    if owner.is_empty()
        || name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains('|')
    {
        return None;
    }
    for kind in ["art", "portraits", "icons"] {
        if let Some(dir) = beside(owner, kind) {
            let path = dir.join(name);
            if path.is_file() {
                return Some(path);
            }
            if kind == "art" {
                let nested = dir.join("rulesets").join(name);
                if nested.is_file() {
                    return Some(nested);
                }
            }
        }
    }
    None
}

pub fn list_ext(dir: &Path, extensions: &[&str]) -> Vec<String> {
    let mut names = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_string();
            if entry.path().is_file()
                && safe_name(&name, extensions).as_deref() == Some(name.as_str())
            {
                Some(name)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn beside(scenario_file: &str, extension: &str) -> Option<PathBuf> {
    if scenario_file.is_empty() {
        return None;
    }
    let yaml = crate::hold::scenarios_dir().join(scenario_file);
    Some(yaml.with_extension(extension))
}

pub fn list(dir: &Path) -> Vec<String> {
    let mut names = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_string();
            if entry.path().is_file()
                && safe_name(&name, EXTENSIONS).as_deref() == Some(name.as_str())
            {
                Some(name)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    names.sort();
    names
}

pub fn store(dir: &Path, source: &Path) -> Result<String, String> {
    let raw = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "That file has no name.".to_string())?;
    let safe = safe_name(raw, EXTENSIONS)
        .ok_or_else(|| "Use an audio file: ogg, mp3, wav, m4a, aac, flac, or webm.".to_string())?;
    let len = fs::metadata(source)
        .map_err(|_| "That file could not be read.".to_string())?
        .len();
    if len == 0 {
        return Err("The file was empty.".into());
    }
    if len > MAX_BYTES {
        return Err("That loop is too large (24 MB max).".into());
    }
    fs::create_dir_all(dir).map_err(|_| "The audio folder could not be created.".to_string())?;
    let ext = safe.rsplit('.').next().unwrap_or("");
    if ext == "flac" {
        fs::copy(source, dir.join(&safe))
            .map_err(|_| "The loop could not be stored.".to_string())?;
        return Ok(safe);
    }
    let stem = safe
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(safe.as_str());
    let name = format!("{stem}.flac");
    let pcm = read_pcm(source)?;
    let bytes = to_flac(&pcm)?;
    let dest = dir.join(&name);
    let partial = dir.join(format!(".{name}.part"));
    if fs::write(&partial, &bytes).is_err() {
        let _ = fs::remove_file(&partial);
        return Err("The loop could not be stored.".into());
    }
    if fs::rename(&partial, &dest).is_err() {
        let _ = fs::remove_file(&partial);
        return Err("The loop could not be stored.".into());
    }
    Ok(name)
}

struct Brought {
    samples: Vec<i32>,
    channels: usize,
    rate: usize,
}

fn read_pcm(path: &Path) -> Result<Brought, String> {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::DecoderOptions;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    let file = fs::File::open(path).map_err(|_| "That file could not be read.".to_string())?;
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|ext| ext.to_str()) {
        hint.with_extension(&ext.to_ascii_lowercase());
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            source,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|_| "That file could not be converted to FLAC.".to_string())?;
    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| "That file could not be converted to FLAC.".to_string())?;
    let track_id = track.id;
    let rate = track.codec_params.sample_rate.unwrap_or(44_100).max(1) as usize;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|_| "That file could not be converted to FLAC.".to_string())?;
    let mut samples = Vec::new();
    let mut channels = 0usize;
    while let Ok(packet) = format.next_packet() {
        if packet.track_id() != track_id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else {
            continue;
        };
        if decoded.frames() == 0 {
            continue;
        }
        let spec = *decoded.spec();
        let width = spec.channels.count().max(1);
        let mut buffer = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buffer.copy_interleaved_ref(decoded);
        let interleaved = buffer.samples();
        let frames = interleaved.len() / width;
        if channels == 0 {
            channels = width.min(8);
        }
        for frame in 0..frames {
            if width <= 8 {
                for channel in 0..width {
                    samples.push(pcm16(interleaved[frame * width + channel]));
                }
            } else {
                let mut sum = 0.0f32;
                for channel in 0..width {
                    sum += interleaved[frame * width + channel];
                }
                samples.push(pcm16(sum / width as f32));
                channels = 1;
            }
        }
    }
    if samples.is_empty() || channels == 0 {
        return Err("That file could not be converted to FLAC.".into());
    }
    Ok(Brought {
        samples,
        channels,
        rate,
    })
}

fn pcm16(sample: f32) -> i32 {
    let sample = if sample.is_finite() { sample } else { 0.0 };
    (sample.clamp(-1.0, 1.0) * 32767.0).round() as i32
}

fn to_flac(pcm: &Brought) -> Result<Vec<u8>, String> {
    use flacenc::bitsink::ByteSink;
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;

    let source = flacenc::source::MemSource::from_samples(&pcm.samples, pcm.channels, 16, pcm.rate);
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|_| "That file could not be converted to FLAC.".to_string())?;
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
        .map_err(|_| "That file could not be converted to FLAC.".to_string())?;
    let mut sink = ByteSink::new();
    stream
        .write(&mut sink)
        .map_err(|_| "That file could not be converted to FLAC.".to_string())?;
    Ok(sink.as_slice().to_vec())
}

pub fn store_file(dir: &Path, source: &Path, extensions: &[&str]) -> Result<String, String> {
    let raw = source
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "That file has no name.".to_string())?;
    let safe = safe_name(raw, extensions)
        .ok_or_else(|| format!("Use a {} file.", extensions.join(", ")))?;
    let len = fs::metadata(source)
        .map_err(|_| "That file could not be read.".to_string())?
        .len();
    if len == 0 {
        return Err("The file was empty.".into());
    }
    if len > MAX_BYTES {
        return Err("That file is too large (24 MB max).".into());
    }
    fs::create_dir_all(dir).map_err(|_| "The library folder could not be created.".to_string())?;
    fs::copy(source, dir.join(&safe)).map_err(|_| "The file could not be stored.".to_string())?;
    Ok(safe)
}

fn safe_name(name: &str, extensions: &[&str]) -> Option<String> {
    let raw = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    let ext = Path::new(raw)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !extensions.contains(&ext.as_str()) {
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
    let cleaned = cleaned
        .trim_matches(['.', '-'])
        .chars()
        .take(60)
        .collect::<String>();
    let cleaned = cleaned.trim_matches(['.', '-']).to_string();
    if cleaned.is_empty() {
        None
    } else {
        Some(format!("{cleaned}.{ext}"))
    }
}

/// Smallest gap between loop start and loop end, as a fraction of the clip.
pub const LOOP_GAP: f32 = 0.01;

const CROSSFADE_MAX: f32 = 8.0;

/// Loudest clip gain. 1 is the recording. 4 is four times that level.
pub const GAIN_MAX: f32 = 4.0;

/// Which shelf a library clip was added to. Empty means the scenario still decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SoundRole {
    #[default]
    Inferred,
    Sfx,
    Music,
    Amb,
}

/// Where a preview loops, how loud it is, and how it fades.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoopSpan {
    pub start: f32,
    pub end: f32,
    pub crossfade: f32,
    pub gain: f32,
    pub looping: bool,
    pub fade_in: f32,
    pub fade_out: f32,
    /// Random pitch range in semitones. Equal ends keep the recorded pitch.
    pub pitch_min: f32,
    pub pitch_max: f32,
    /// Random gain multiplier. Equal ends keep the gain slider.
    pub volume_min: f32,
    pub volume_max: f32,
    pub role: SoundRole,
    /// Tone filter. Off leaves the recording untouched.
    pub filter: ToneFilter,
    /// Cutoff in hertz.
    pub cutoff: f32,
    /// Resonance. 0.7 is a gentle slope.
    pub resonance: f32,
}

/// A tone control on a clip. Off is the recording as it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToneFilter {
    Off,
    Low,
    High,
    Band,
}

impl LoopSpan {
    pub fn full() -> Self {
        Self {
            start: 0.0,
            end: 1.0,
            crossfade: 0.0,
            gain: 1.0,
            looping: true,
            fade_in: 0.0,
            fade_out: 0.0,
            pitch_min: 0.0,
            pitch_max: 0.0,
            volume_min: 1.0,
            volume_max: 1.0,
            role: SoundRole::Inferred,
            filter: ToneFilter::Off,
            cutoff: 1200.0,
            resonance: 0.7,
        }
    }

    pub fn hears_filter(self) -> bool {
        self.filter != ToneFilter::Off
    }

    /// The clip player tops out at the recorded level. A filter, or a gain past that, plays from the samples.
    pub fn needs_voice(self) -> bool {
        self.hears_filter() || self.gain > 1.0
    }

    pub fn with_filter(self, filter: ToneFilter) -> Self {
        Self { filter, ..self }.ordered()
    }

    pub fn with_cutoff(self, cutoff: f32) -> Self {
        Self { cutoff, ..self }.ordered()
    }

    pub fn with_resonance(self, resonance: f32) -> Self {
        Self { resonance, ..self }.ordered()
    }

    /// The whole file, so the player can loop natively.
    pub fn covers_file(self) -> bool {
        self.start <= 0.001 && self.end >= 0.999
    }

    /// Native whole-file looping. A fade or a crossfade stays on the seek path.
    pub fn native_loop(self) -> bool {
        self.looping
            && self.covers_file()
            && self.crossfade <= 0.05
            && self.fade_in <= 0.05
            && self.fade_out <= 0.05
    }

    /// Start stays left of end. A crossed pair is swapped, then opened by [`LOOP_GAP`].
    pub fn ordered(self) -> Self {
        let mut start = finite(self.start).clamp(0.0, 1.0);
        let mut end = finite(self.end).clamp(0.0, 1.0);
        if start > end {
            std::mem::swap(&mut start, &mut end);
        }
        if end - start < LOOP_GAP {
            if start + LOOP_GAP <= 1.0 {
                end = start + LOOP_GAP;
            } else {
                end = 1.0;
                start = 1.0 - LOOP_GAP;
            }
        }
        let mut pitch_min = finite(self.pitch_min).clamp(-12.0, 12.0);
        let mut pitch_max = finite(self.pitch_max).clamp(-12.0, 12.0);
        if pitch_min > pitch_max {
            std::mem::swap(&mut pitch_min, &mut pitch_max);
        }
        let mut volume_min = finite(self.volume_min).clamp(0.0, 1.0);
        let mut volume_max = finite(self.volume_max).clamp(0.0, 1.0);
        if volume_min > volume_max {
            std::mem::swap(&mut volume_min, &mut volume_max);
        }
        Self {
            start,
            end,
            crossfade: finite(self.crossfade).clamp(0.0, CROSSFADE_MAX),
            gain: finite(self.gain).clamp(0.0, GAIN_MAX),
            fade_in: finite(self.fade_in).clamp(0.0, CROSSFADE_MAX),
            fade_out: finite(self.fade_out).clamp(0.0, CROSSFADE_MAX),
            pitch_min,
            pitch_max,
            volume_min,
            volume_max,
            cutoff: finite(self.cutoff).clamp(40.0, 16_000.0),
            resonance: finite(self.resonance).clamp(0.2, 12.0),
            ..self
        }
    }

    /// Move the start mark. It stays left of the end by [`LOOP_GAP`].
    pub fn with_start(self, start: f32) -> Self {
        let end = self.end.clamp(LOOP_GAP, 1.0);
        let start = finite(start).clamp(0.0, end - LOOP_GAP);
        Self { start, end, ..self }
    }

    /// Move the end mark. It stays right of the start by [`LOOP_GAP`].
    pub fn with_end(self, end: f32) -> Self {
        let start = self.start.clamp(0.0, 1.0 - LOOP_GAP);
        let end = finite(end).clamp(start + LOOP_GAP, 1.0);
        Self { start, end, ..self }
    }

    pub fn with_crossfade(self, crossfade: f32) -> Self {
        Self { crossfade, ..self }.ordered()
    }

    pub fn with_gain(self, gain: f32) -> Self {
        Self { gain, ..self }.ordered()
    }

    pub fn with_fade_in(self, fade_in: f32) -> Self {
        Self { fade_in, ..self }.ordered()
    }

    pub fn with_fade_out(self, fade_out: f32) -> Self {
        Self { fade_out, ..self }.ordered()
    }

    pub fn with_looping(self, looping: bool) -> Self {
        Self { looping, ..self }.ordered()
    }

    pub fn with_role(self, role: SoundRole) -> Self {
        Self { role, ..self }.ordered()
    }

    pub fn with_pitch_min(self, pitch_min: f32) -> Self {
        Self { pitch_min, ..self }.ordered()
    }

    pub fn with_pitch_max(self, pitch_max: f32) -> Self {
        Self { pitch_max, ..self }.ordered()
    }

    pub fn with_volume_min(self, volume_min: f32) -> Self {
        Self { volume_min, ..self }.ordered()
    }

    pub fn with_volume_max(self, volume_max: f32) -> Self {
        Self { volume_max, ..self }.ordered()
    }

    /// Body of a loop, before the overlap. Fade in shapes the first pass only.
    /// Fade out is not applied here: a looping seam uses [`cross_gains`].
    pub fn loop_body(self, time: f64, start: f64, first: bool) -> f32 {
        let mut level = finite(self.gain).clamp(0.0, GAIN_MAX);
        if first && self.fade_in > 0.05 {
            let into = (time - start).max(0.0);
            level *= (into as f32 / self.fade_in).clamp(0.0, 1.0);
        }
        level
    }

    /// One play through the region: fade in from the start, fade out into the end.
    pub fn once_level(self, time: f64, start: f64, end: f64) -> f32 {
        let mut level = self.loop_body(time, start, true);
        if self.fade_out > 0.05 {
            let remain = (end - time).max(0.0);
            level *= (remain as f32 / self.fade_out).clamp(0.0, 1.0);
        }
        level
    }
}

/// Equal-power loop crossfade. `t` is 0 at the start of the overlap and 1 at the end.
/// The squares of the two gains sum to 1, so the seam stays at the same loudness.
pub fn cross_gains(t: f64) -> (f32, f32) {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let angle = t * std::f64::consts::FRAC_PI_2;
    (angle.cos() as f32, angle.sin() as f32)
}

fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

#[derive(Serialize, Deserialize)]
struct LoopFile {
    #[serde(default)]
    start: f32,
    #[serde(default = "one")]
    end: f32,
    #[serde(default)]
    crossfade: f32,
    #[serde(default = "unity")]
    gain: f32,
    #[serde(default = "yes")]
    looping: bool,
    #[serde(default)]
    fade_in: f32,
    #[serde(default)]
    fade_out: f32,
    #[serde(default)]
    pitch_min: f32,
    #[serde(default)]
    pitch_max: f32,
    #[serde(default = "unity")]
    volume_min: f32,
    #[serde(default = "unity")]
    volume_max: f32,
    #[serde(default)]
    role: String,
    #[serde(default)]
    filter: String,
    #[serde(default = "default_cutoff")]
    cutoff: f32,
    #[serde(default = "default_q")]
    resonance: f32,
}

fn one() -> f32 {
    1.0
}

fn unity() -> f32 {
    1.0
}

fn yes() -> bool {
    true
}

fn default_cutoff() -> f32 {
    1200.0
}

fn default_q() -> f32 {
    0.7
}

pub fn tone_name(filter: ToneFilter) -> &'static str {
    match filter {
        ToneFilter::Off => "off",
        ToneFilter::Low => "low",
        ToneFilter::High => "high",
        ToneFilter::Band => "band",
    }
}

pub fn tone_from(name: &str) -> ToneFilter {
    match name {
        "low" => ToneFilter::Low,
        "high" => ToneFilter::High,
        "band" => ToneFilter::Band,
        _ => ToneFilter::Off,
    }
}

/// Log slider position for a cutoff in hertz, 0 at 80 Hz and 1 at 12 kHz.
pub fn cutoff_unit(hz: f32) -> f32 {
    let hz = finite(hz).clamp(80.0, 12_000.0);
    (hz / 80.0).ln() / (12_000.0_f32 / 80.0).ln()
}

pub fn cutoff_hz(unit: f32) -> f32 {
    let unit = if unit.is_finite() {
        unit.clamp(0.0, 1.0)
    } else {
        0.0
    };
    80.0 * (12_000.0_f32 / 80.0).powf(unit)
}

/// One biquad. Coefficient changes keep the delay state, so a moving cutoff does not click.
#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    pub fn new() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    pub fn set(&mut self, filter: ToneFilter, cutoff: f32, resonance: f32, rate: f32) {
        if filter == ToneFilter::Off || rate < 1000.0 {
            self.b0 = 1.0;
            self.b1 = 0.0;
            self.b2 = 0.0;
            self.a1 = 0.0;
            self.a2 = 0.0;
            return;
        }
        let q = finite(resonance).clamp(0.2, 12.0);
        let nyquist = rate * 0.45;
        let freq = finite(cutoff).clamp(40.0, nyquist);
        let w0 = 2.0 * std::f32::consts::PI * (freq / rate);
        let cos = w0.cos();
        let sin = w0.sin();
        let alpha = sin / (2.0 * q);
        let (b0, b1, b2, a0, a1, a2) = match filter {
            ToneFilter::Low => {
                let b0 = (1.0 - cos) * 0.5;
                (b0, 1.0 - cos, b0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
            }
            ToneFilter::High => {
                let b0 = (1.0 + cos) * 0.5;
                (b0, -(1.0 + cos), b0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha)
            }
            ToneFilter::Band => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            ToneFilter::Off => (1.0, 0.0, 0.0, 1.0, 0.0, 0.0),
        };
        let a0 = if a0.abs() < 1e-8 { 1.0 } else { a0 };
        self.b0 = b0 / a0;
        self.b1 = b1 / a0;
        self.b2 = b2 / a0;
        self.a1 = a1 / a0;
        self.a2 = a2 / a0;
    }

    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

impl Default for Biquad {
    fn default() -> Self {
        Self::new()
    }
}

fn role_name(role: SoundRole) -> String {
    match role {
        SoundRole::Sfx => "sfx",
        SoundRole::Music => "music",
        SoundRole::Amb => "amb",
        SoundRole::Inferred => "",
    }
    .into()
}

fn role_from(name: &str) -> SoundRole {
    match name {
        "sfx" => SoundRole::Sfx,
        "music" => SoundRole::Music,
        "amb" => SoundRole::Amb,
        _ => SoundRole::Inferred,
    }
}

impl From<LoopSpan> for LoopFile {
    fn from(span: LoopSpan) -> Self {
        Self {
            start: span.start,
            end: span.end,
            crossfade: span.crossfade,
            gain: span.gain,
            looping: span.looping,
            fade_in: span.fade_in,
            fade_out: span.fade_out,
            pitch_min: span.pitch_min,
            pitch_max: span.pitch_max,
            volume_min: span.volume_min,
            volume_max: span.volume_max,
            role: role_name(span.role),
            filter: tone_name(span.filter).into(),
            cutoff: span.cutoff,
            resonance: span.resonance,
        }
    }
}

/// `<stem>.loop.json` beside the audio file.
pub fn sidecar(audio: &Path) -> PathBuf {
    let stem = audio
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("loop");
    audio.with_file_name(format!("{stem}.loop.json"))
}

/// Saved points, or a full-file loop when the sidecar is missing or unreadable.
pub fn read_span(audio: &Path) -> LoopSpan {
    let Ok(text) = fs::read_to_string(sidecar(audio)) else {
        return LoopSpan::full();
    };
    serde_json::from_str::<LoopFile>(&text)
        .map(|file| LoopSpan {
            start: file.start,
            end: file.end,
            crossfade: file.crossfade,
            gain: file.gain,
            looping: file.looping,
            fade_in: file.fade_in,
            fade_out: file.fade_out,
            pitch_min: file.pitch_min,
            pitch_max: file.pitch_max,
            volume_min: file.volume_min,
            volume_max: file.volume_max,
            role: role_from(&file.role),
            filter: tone_from(&file.filter),
            cutoff: file.cutoff,
            resonance: file.resonance,
        })
        .unwrap_or_else(|_| LoopSpan::full())
        .ordered()
}

pub fn write_span(audio: &Path, span: LoopSpan) -> Result<(), String> {
    let span = span.ordered();
    let body = serde_json::to_string_pretty(&LoopFile::from(span))
        .map_err(|_| "The loop points could not be saved.".to_string())?;
    fs::write(sidecar(audio), format!("{body}\n"))
        .map_err(|_| "The loop points could not be saved.".to_string())
}

struct Stage {
    path: String,
    span: LoopSpan,
}

fn stage_slot() -> &'static Mutex<Option<Stage>> {
    static STAGE: OnceLock<Mutex<Option<Stage>>> = OnceLock::new();
    STAGE.get_or_init(|| Mutex::new(None))
}

/// The points on the card: the drag in progress, or the sidecar.
pub fn shown(audio: &Path) -> LoopSpan {
    let key = audio.to_string_lossy();
    if let Ok(guard) = stage_slot().lock() {
        if let Some(stage) = guard.as_ref() {
            if stage.path == key {
                return stage.span;
            }
        }
    }
    read_span(audio)
}

/// Hold points while a drag or slider is moving. The sidecar is written on commit.
pub fn stage(audio: &Path, span: LoopSpan) {
    let span = span.ordered();
    if let Ok(mut guard) = stage_slot().lock() {
        *guard = Some(Stage {
            path: audio.to_string_lossy().into_owned(),
            span,
        });
    }
}

pub fn clear_stage(audio: &Path) {
    let key = audio.to_string_lossy();
    if let Ok(mut guard) = stage_slot().lock() {
        if guard.as_ref().is_some_and(|stage| stage.path == key) {
            *guard = None;
        }
    }
}

pub fn commit(audio: &Path, span: LoopSpan) -> Result<(), String> {
    let result = write_span(audio, span);
    clear_stage(audio);
    result
}

pub fn is_playlist(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with(".playlist.json"))
}

/// The span on a card. A playlist keeps it inside the playlist file.
pub fn shown_asset(path: &Path) -> LoopSpan {
    if let Some(span) = staged(path) {
        return span;
    }
    if is_playlist(path) {
        read_playlist(path)
            .map(|list| list.span)
            .unwrap_or_else(LoopSpan::full)
            .ordered()
    } else {
        read_span(path)
    }
}

pub fn commit_asset(path: &Path, span: LoopSpan) -> Result<(), String> {
    if is_playlist(path) {
        let takes = read_playlist(path)
            .map(|list| list.takes)
            .unwrap_or_default();
        let result = write_playlist(path, &takes, span);
        clear_stage(path);
        result
    } else {
        commit(path, span)
    }
}

fn staged(path: &Path) -> Option<LoopSpan> {
    let key = path.to_string_lossy();
    let guard = stage_slot().lock().ok()?;
    guard
        .as_ref()
        .filter(|stage| stage.path == key)
        .map(|stage| stage.span)
}

/// Playback rate and a gain multiplier inside the random ranges.
pub fn vary(span: LoopSpan, pitch_unit: f32, volume_unit: f32) -> (f32, f32) {
    let span = span.ordered();
    let pitch = lerp(span.pitch_min, span.pitch_max, pitch_unit);
    let rate = 2f32.powf(pitch / 12.0);
    let level = lerp(span.volume_min, span.volume_max, volume_unit);
    (rate.clamp(0.25, 4.0), level.clamp(0.0, 1.0))
}

/// Two different units from the clock, for one pitch roll and one volume roll.
pub fn roll() -> (f32, f32) {
    let tick = web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(1) as u64;
    let mixed = tick.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let pitch = ((mixed >> 40) as u32 as f32) / 16_777_216.0;
    let volume = ((mixed.wrapping_mul(0xBF58_476D_1CE4_E5B9) >> 40) as u32 as f32) / 16_777_216.0;
    (pitch.clamp(0.0, 1.0), volume.clamp(0.0, 1.0))
}

fn lerp(from: f32, to: f32, unit: f32) -> f32 {
    let unit = if unit.is_finite() {
        unit.clamp(0.0, 1.0)
    } else {
        0.0
    };
    from + (to - from) * unit
}

#[derive(Clone, Debug, PartialEq)]
pub struct Playlist {
    pub file: String,
    pub takes: Vec<String>,
    pub span: LoopSpan,
}

#[derive(Serialize, Deserialize)]
struct PlaylistFile {
    #[serde(default)]
    takes: Vec<String>,
    #[serde(flatten)]
    span: LoopFile,
}

pub fn playlists(dir: &Path) -> Vec<Playlist> {
    let mut lists = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_file() && is_playlist(&entry.path()))
        .filter_map(|entry| read_playlist(&entry.path()))
        .collect::<Vec<_>>();
    lists.sort_by(|a, b| a.file.cmp(&b.file));
    lists
}

pub fn read_playlist(path: &Path) -> Option<Playlist> {
    let text = fs::read_to_string(path).ok()?;
    let file = serde_json::from_str::<PlaylistFile>(&text).ok()?;
    let name = path.file_name()?.to_str()?.to_string();
    Some(Playlist {
        file: name,
        takes: tidy_takes(file.takes),
        span: LoopSpan {
            start: file.span.start,
            end: file.span.end,
            crossfade: file.span.crossfade,
            gain: file.span.gain,
            looping: file.span.looping,
            fade_in: file.span.fade_in,
            fade_out: file.span.fade_out,
            pitch_min: file.span.pitch_min,
            pitch_max: file.span.pitch_max,
            volume_min: file.span.volume_min,
            volume_max: file.span.volume_max,
            role: role_from(&file.span.role),
            filter: tone_from(&file.span.filter),
            cutoff: file.span.cutoff,
            resonance: file.span.resonance,
        }
        .ordered(),
    })
}

fn tidy_takes(takes: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for take in takes {
        if take.is_empty() || out.iter().any(|have| have == &take) {
            continue;
        }
        out.push(take);
    }
    out
}

fn write_playlist(path: &Path, takes: &[String], span: LoopSpan) -> Result<(), String> {
    let body = PlaylistFile {
        takes: tidy_takes(takes.to_vec()),
        span: LoopFile::from(span.ordered()),
    };
    let text = serde_json::to_string_pretty(&body)
        .map_err(|_| "The playlist could not be saved.".to_string())?;
    fs::write(path, format!("{text}\n")).map_err(|_| "The playlist could not be saved.".to_string())
}

/// Group `first` with `more` under `{stem}.playlist.json`.
pub fn create_playlist(
    dir: &Path,
    first: &str,
    more: &[String],
    span: LoopSpan,
) -> Result<String, String> {
    let stem = Path::new(first)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .ok_or_else(|| "That take has no name.".to_string())?;
    let file = format!("{stem}.playlist.json");
    let path = dir.join(&file);
    let mut takes = vec![first.to_string()];
    takes.extend(more.iter().cloned());
    if path.is_file() {
        if let Some(existing) = read_playlist(&path) {
            takes.extend(existing.takes);
        }
    }
    fs::create_dir_all(dir).map_err(|_| "The audio folder could not be created.".to_string())?;
    write_playlist(&path, &takes, span)?;
    Ok(file)
}

pub fn append_takes(dir: &Path, playlist_file: &str, more: &[String]) -> Result<String, String> {
    let path = dir.join(playlist_file);
    let existing =
        read_playlist(&path).ok_or_else(|| "That playlist is not in the library.".to_string())?;
    let mut takes = existing.takes;
    takes.extend(more.iter().cloned());
    write_playlist(&path, &takes, existing.span)?;
    Ok(playlist_file.to_string())
}

/// A take other than `previous` when the playlist has more than one.
pub fn pick_take(takes: &[String], previous: &str, unit: f32) -> Option<String> {
    let takes = tidy_takes(takes.to_vec());
    if takes.is_empty() {
        return None;
    }
    let pool: Vec<&String> = takes
        .iter()
        .filter(|take| take.as_str() != previous)
        .collect();
    let pool = if pool.is_empty() {
        takes.iter().collect::<Vec<_>>()
    } else {
        pool
    };
    let unit = if unit.is_finite() {
        unit.clamp(0.0, 0.999)
    } else {
        0.0
    };
    let index = (unit * pool.len() as f32) as usize;
    pool.get(index).map(|take| (*take).clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_reaches_four_times_the_recording() {
        let loud = LoopSpan::full().with_gain(4.0);
        assert!((loud.gain - 4.0).abs() < 1e-4);
        assert!((loud.loop_body(1.0, 0.0, false) - 4.0).abs() < 1e-4);
        assert!(loud.needs_voice());
        let capped = loud.with_gain(9.0);
        assert!((capped.gain - 4.0).abs() < 1e-4);
        assert!(!LoopSpan::full().needs_voice());
    }

    #[test]
    fn an_imported_wav_is_stored_as_flac() {
        let dir = std::env::temp_dir().join(format!(
            "dm-flac-{}-{}",
            std::process::id(),
            web_time::SystemTime::now()
                .duration_since(web_time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("Slipway Fog.wav");
        fs::write(&wav, tone_wav()).unwrap();
        let library = dir.join("library");
        let name = store(&library, &wav).unwrap();
        assert_eq!(name, "Slipway-Fog.flac");
        let stored = fs::read(library.join(&name)).unwrap();
        assert!(stored.starts_with(b"fLaC"));
        assert!(!library.join("Slipway-Fog.wav").exists());
        let again = store(&library, &library.join(&name)).unwrap();
        assert_eq!(again, "Slipway-Fog.flac");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stereo_import_stays_stereo_and_a_mono_import_stays_mono() {
        let dir = std::env::temp_dir().join(format!(
            "dm-channels-{}-{}",
            std::process::id(),
            web_time::SystemTime::now()
                .duration_since(web_time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let library = dir.join("library");
        fs::create_dir_all(&library).unwrap();
        let mono = dir.join("bell.wav");
        fs::write(&mono, wav(1, &vec![8_000; 400])).unwrap();
        let mono_name = store(&library, &mono).unwrap();
        let mono_pcm = read_pcm(&library.join(&mono_name)).unwrap();
        assert_eq!(mono_pcm.channels, 1);

        let mut stereo = Vec::new();
        for _ in 0..400 {
            stereo.push(12_000);
            stereo.push(-12_000);
        }
        let wide = dir.join("nave.wav");
        fs::write(&wide, wav(2, &stereo)).unwrap();
        let wide_name = store(&library, &wide).unwrap();
        let wide_pcm = read_pcm(&library.join(&wide_name)).unwrap();
        assert_eq!(wide_pcm.channels, 2);
        assert!(wide_pcm.samples[0] > 4_000, "left {}", wide_pcm.samples[0]);
        assert!(
            wide_pcm.samples[1] < -4_000,
            "right {}",
            wide_pcm.samples[1]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    fn wav(channels: u16, samples: &[i16]) -> Vec<u8> {
        let mut frames = Vec::new();
        for sample in samples {
            frames.extend(sample.to_le_bytes());
        }
        let block = channels * 2;
        let rate = 8000u32;
        let mut header = Vec::new();
        header.extend(b"RIFF");
        header.extend(((36 + frames.len()) as u32).to_le_bytes());
        header.extend(b"WAVEfmt ");
        header.extend(16u32.to_le_bytes());
        header.extend(1u16.to_le_bytes());
        header.extend(channels.to_le_bytes());
        header.extend(rate.to_le_bytes());
        header.extend((rate * u32::from(block)).to_le_bytes());
        header.extend(block.to_le_bytes());
        header.extend(16u16.to_le_bytes());
        header.extend(b"data");
        header.extend((frames.len() as u32).to_le_bytes());
        header.extend(frames);
        header
    }

    fn tone_wav() -> Vec<u8> {
        let mut frames = Vec::new();
        for i in 0..800 {
            let sample =
                (2800.0 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 8000.0).sin()) as i16;
            frames.extend(sample.to_le_bytes());
        }
        let mut header = Vec::new();
        header.extend(b"RIFF");
        header.extend(((36 + frames.len()) as u32).to_le_bytes());
        header.extend(b"WAVEfmt ");
        header.extend(16u32.to_le_bytes());
        header.extend(1u16.to_le_bytes());
        header.extend(1u16.to_le_bytes());
        header.extend(8000u32.to_le_bytes());
        header.extend(16000u32.to_le_bytes());
        header.extend(2u16.to_le_bytes());
        header.extend(16u16.to_le_bytes());
        header.extend(b"data");
        header.extend((frames.len() as u32).to_le_bytes());
        header.extend(frames);
        header
    }

    #[test]
    fn a_loop_sidecar_round_trips_and_keeps_start_before_end() {
        let dir = std::env::temp_dir().join(format!(
            "dm-loop-{}-{}",
            std::process::id(),
            web_time::SystemTime::now()
                .duration_since(web_time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        let audio = dir.join("night-bed.mp3");

        let saved = LoopSpan {
            start: 0.25,
            end: 0.8,
            crossfade: 1.25,
            gain: 0.4,
            fade_in: 1.0,
            fade_out: 2.0,
            looping: false,
            role: SoundRole::Sfx,
            filter: ToneFilter::Low,
            cutoff: 400.0,
            resonance: 1.4,
            ..LoopSpan::full()
        };
        write_span(&audio, saved).unwrap();
        assert!(dir.join("night-bed.loop.json").is_file());
        let loaded = read_span(&audio);
        assert!((loaded.start - 0.25).abs() < 1e-4);
        assert!((loaded.end - 0.8).abs() < 1e-4);
        assert!((loaded.crossfade - 1.25).abs() < 1e-4);
        assert!((loaded.gain - 0.4).abs() < 1e-4);
        assert!((loaded.fade_in - 1.0).abs() < 1e-4);
        assert!((loaded.fade_out - 2.0).abs() < 1e-4);
        assert!(!loaded.looping);
        assert_eq!(loaded.role, SoundRole::Sfx);
        assert_eq!(loaded.filter, ToneFilter::Low);
        assert!((loaded.cutoff - 400.0).abs() < 1e-3);
        assert!((loaded.resonance - 1.4).abs() < 1e-3);
        assert!(loaded.start < loaded.end);
        fs::write(
            dir.join("night-bed.loop.json"),
            "{\"start\":0.1,\"end\":0.9}\n",
        )
        .unwrap();
        let legacy = read_span(&audio);
        assert!((legacy.gain - 1.0).abs() < 1e-4);
        assert!(legacy.looping);
        assert_eq!(legacy.role, SoundRole::Inferred);
        assert_eq!(legacy.filter, ToneFilter::Off);
        assert!((legacy.pitch_min).abs() < 1e-4 && (legacy.pitch_max).abs() < 1e-4);
        assert!((legacy.volume_min - 1.0).abs() < 1e-4 && (legacy.volume_max - 1.0).abs() < 1e-4);

        let crossed = LoopSpan {
            start: 0.9,
            end: 0.2,
            crossfade: 3.0,
            ..LoopSpan::full()
        };
        write_span(&audio, crossed).unwrap();
        let loaded = read_span(&audio);
        assert!(loaded.start < loaded.end);
        assert!(loaded.end - loaded.start >= LOOP_GAP - 1e-4);
        assert!((loaded.crossfade - 3.0).abs() < 1e-4);

        let pulled = LoopSpan {
            start: 0.2,
            end: 0.5,
            crossfade: 0.0,
            ..LoopSpan::full()
        }
        .with_start(0.95);
        assert!(pulled.start < pulled.end);
        assert!(pulled.end - pulled.start >= LOOP_GAP - 1e-4);

        let missing = read_span(&dir.join("absent.ogg"));
        assert_eq!(missing, LoopSpan::full());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_playlist_picks_a_different_take_and_pitch_stays_in_range() {
        let dir = std::env::temp_dir().join(format!(
            "dm-playlist-{}-{}",
            std::process::id(),
            web_time::SystemTime::now()
                .duration_since(web_time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        let span = LoopSpan {
            pitch_min: 12.0,
            pitch_max: -12.0,
            volume_min: 0.8,
            volume_max: 0.2,
            role: SoundRole::Sfx,
            looping: false,
            ..LoopSpan::full()
        }
        .ordered();
        assert!(span.pitch_min < span.pitch_max);
        assert!(span.volume_min < span.volume_max);
        let (low_rate, low_level) = vary(span, 0.0, 0.0);
        let (high_rate, high_level) = vary(span, 1.0, 1.0);
        assert!((low_rate - 0.5).abs() < 1e-3);
        assert!((high_rate - 2.0).abs() < 1e-3);
        assert!((low_level - 0.2).abs() < 1e-4);
        assert!((high_level - 0.8).abs() < 1e-4);

        let file = create_playlist(
            &dir,
            "foot-l.mp3",
            &["foot-r.mp3".into(), "foot-l.mp3".into()],
            span,
        )
        .unwrap();
        append_takes(&dir, &file, &["scuff.mp3".into()]).unwrap();
        let list = read_playlist(&dir.join(&file)).unwrap();
        assert_eq!(list.takes, vec!["foot-l.mp3", "foot-r.mp3", "scuff.mp3"]);
        assert_eq!(list.span.role, SoundRole::Sfx);
        let again = pick_take(&list.takes, "foot-l.mp3", 0.0).unwrap();
        assert_ne!(again, "foot-l.mp3");
        assert_eq!(
            pick_take(&list.takes, "foot-l.mp3", 0.0).as_deref(),
            Some("foot-r.mp3")
        );
        assert_eq!(playlists(&dir).len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_crossfade_keeps_the_same_loudness_across_the_join() {
        for step in 0..=8 {
            let t = f64::from(step) / 8.0;
            let (out, inn) = cross_gains(t);
            let power = out * out + inn * inn;
            assert!((power - 1.0).abs() < 1e-4, "{t} dropped to {power}");
        }
        let span = LoopSpan {
            gain: 1.0,
            fade_in: 0.5,
            fade_out: 0.5,
            ..LoopSpan::full()
        };
        let body = span.loop_body(10.0, 2.0, false);
        assert!((body - 1.0).abs() < 1e-4);
        let leaving = span.once_level(9.8, 0.0, 10.0);
        assert!(leaving < 0.6);
    }

    #[test]
    fn a_low_pass_keeps_a_steady_tone_and_holds_back_a_high_one() {
        let mut low = Biquad::new();
        low.set(ToneFilter::Low, 200.0, 0.7, 48_000.0);
        let mut steady = 0.0f32;
        for _ in 0..2_000 {
            steady = low.process(1.0);
        }
        assert!(steady > 0.9, "{steady}");
        let mut high = 0.0f32;
        for step in 0..4_000 {
            let x = if step % 2 == 0 { 1.0 } else { -1.0 };
            high = low.process(x);
        }
        assert!(high.abs() < 0.2, "{high}");
        let mut hip = Biquad::new();
        hip.set(ToneFilter::High, 4_000.0, 0.7, 48_000.0);
        let mut held = 0.0f32;
        for _ in 0..4_000 {
            held = hip.process(1.0);
        }
        assert!(held.abs() < 0.05, "{held}");
    }
}
