//! Peak columns for a loop, decoded once and kept for the cards.
//!
//! The first look at a file draws a quiet stand-in. A background decode fills
//! the real peaks and wakes the window.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use rune::Waker;

pub const BARS: usize = 72;

enum Slot {
    Pending,
    Ready(Vec<f32>),
}

fn cache() -> &'static Mutex<HashMap<String, Slot>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Slot>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn lengths() -> &'static Mutex<HashMap<String, f64>> {
    static LENGTHS: OnceLock<Mutex<HashMap<String, f64>>> = OnceLock::new();
    LENGTHS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Length in seconds, once [`peaks`] has decoded the file.
pub fn seconds(path: &Path) -> Option<f64> {
    lengths().lock().ok()?.get(path.to_string_lossy().as_ref()).copied()
}

fn remember_length(key: &str, seconds: f64) {
    if seconds > 0.0 {
        if let Ok(mut guard) = lengths().lock() {
            guard.insert(key.to_string(), seconds);
        }
    }
}

fn waker() -> &'static Mutex<Option<Waker>> {
    static WAKER: OnceLock<Mutex<Option<Waker>>> = OnceLock::new();
    WAKER.get_or_init(|| Mutex::new(None))
}

static FRESH: AtomicBool = AtomicBool::new(false);

pub fn set_waker(wake: Waker) {
    if let Ok(mut slot) = waker().lock() {
        *slot = Some(wake);
    }
}

pub fn take_fresh() -> bool {
    FRESH.swap(false, Ordering::Relaxed)
}

pub fn peaks(path: &Path) -> Vec<f32> {
    let key = path.to_string_lossy().into_owned();
    if let Ok(guard) = cache().lock() {
        match guard.get(&key) {
            Some(Slot::Ready(peaks)) => return peaks.clone(),
            Some(Slot::Pending) => return flat(),
            None => {}
        }
    }
    let wake = waker().lock().ok().and_then(|slot| slot.clone());
    let Some(wake) = wake else {
        let (peaks, length) = decode(path);
        remember_length(&key, length);
        if let Ok(mut guard) = cache().lock() {
            guard.insert(key, Slot::Ready(peaks.clone()));
        }
        return peaks;
    };
    if let Ok(mut guard) = cache().lock() {
        guard.insert(key.clone(), Slot::Pending);
    }
    let path = PathBuf::from(path);
    crate::net::background(move || {
        let (peaks, length) = decode(&path);
        remember_length(&key, length);
        if let Ok(mut guard) = cache().lock() {
            guard.insert(key, Slot::Ready(peaks));
        }
        FRESH.store(true, Ordering::Relaxed);
        wake();
    });
    flat()
}

fn flat() -> Vec<f32> {
    vec![0.12; BARS]
}

fn decode(path: &Path) -> (Vec<f32>, f64) {
    let Ok(file) = std::fs::File::open(path) else {
        return (flat(), 0.0);
    };
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|ext| ext.to_str()) {
        hint.with_extension(&ext.to_ascii_lowercase());
    }
    let Ok(probed) = symphonia::default::get_probe().format(
        &hint,
        source,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    ) else {
        return (flat(), 0.0);
    };
    let mut format = probed.format;
    let Some(track) = format.default_track() else {
        return (flat(), 0.0);
    };
    let track_id = track.id;
    let Ok(mut decoder) =
        symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default())
    else {
        return (flat(), 0.0);
    };
    let mut chunks = Vec::new();
    let mut total_frames = 0u64;
    let mut rate = 0u32;
    let mut acc = 0.0f32;
    let mut count = 0u32;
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
        rate = spec.rate;
        total_frames += decoded.frames() as u64;
        let mut buffer = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buffer.copy_interleaved_ref(decoded);
        let channels = spec.channels.count().max(1);
        let samples = buffer.samples();
        let frames = samples.len() / channels;
        for frame in 0..frames {
            let mut peak = 0.0f32;
            for channel in 0..channels {
                peak = peak.max(samples[frame * channels + channel].abs());
            }
            acc = acc.max(peak);
            count += 1;
            if count >= 1024 {
                chunks.push(acc);
                acc = 0.0;
                count = 0;
            }
        }
    }
    if count > 0 {
        chunks.push(acc);
    }
    let length = if rate > 0 { total_frames as f64 / f64::from(rate) } else { 0.0 };
    (resample(&chunks), length)
}

fn resample(chunks: &[f32]) -> Vec<f32> {
    if chunks.is_empty() {
        return flat();
    }
    let mut bars = Vec::with_capacity(BARS);
    for bar in 0..BARS {
        let start = bar * chunks.len() / BARS;
        let end = ((bar + 1) * chunks.len() / BARS).max(start + 1);
        let peak = chunks[start..end.min(chunks.len())]
            .iter()
            .copied()
            .fold(0.0f32, f32::max);
        bars.push(peak);
    }
    let loudest = bars.iter().copied().fold(0.0f32, f32::max).max(0.001);
    for bar in &mut bars {
        *bar = (*bar / loudest).clamp(0.06, 1.0);
    }
    bars
}

/// Horizontal position of a loop mark. Inset so a mark at either end stays visible.
pub fn mark_x(fraction: f32, width: f32) -> f32 {
    if width <= 2.0 {
        return 0.0;
    }
    (fraction.clamp(0.0, 1.0) * width).clamp(1.0, width - 2.0)
}

pub fn shape(peaks: &[f32], size: [f32; 2], head: f32, start: f32, end: f32) -> rune::Shape {
    use rune::{LineCap, Shape};
    let mut drawn = Shape::new();
    let start = start.clamp(0.0, 1.0);
    let end = end.clamp(start, 1.0);
    if size[0] > 1.0 && end > start {
        let x0 = start * size[0];
        let x1 = end * size[0];
        drawn = drawn.rect(
            [x0, 0.0, (x1 - x0).max(1.0), size[1]],
            crate::shell::color("#e8944a").alpha(0.28),
        );
    }
    let count = peaks.len().max(1);
    let gap = 2.0;
    let width = ((size[0] - gap * (count as f32 - 1.0)) / count as f32).max(1.0);
    let mid = size[1] * 0.5;
    let room = (size[1] - 8.0).max(4.0);
    for (index, peak) in peaks.iter().enumerate() {
        let height = (peak * room).max(2.0);
        let x = index as f32 * (width + gap);
        let at = (index as f32 + 0.5) / count as f32;
        let played = at <= head;
        let inside = at >= start && at <= end;
        let ink = if played {
            crate::shell::color("#C6A15A")
        } else if inside {
            crate::shell::color("#a68458")
        } else {
            crate::shell::color("#6d6254")
        };
        drawn = drawn.rounded_rect([x, mid - height * 0.5, width, height], 1.0, ink);
    }
    let orange = crate::shell::color("#f08a3c");
    for fraction in [start, end] {
        let x = mark_x(fraction, size[0]);
        drawn = drawn.line(
            [x, 1.0],
            [x, size[1] - 1.0],
            2.0,
            LineCap::Round,
            orange,
        );
        drawn = drawn.rounded_rect([x - 4.0, 0.0, 8.0, 4.0], 1.0, orange);
    }
    if head > 0.0 && size[0] > 1.0 {
        let x = (head.clamp(0.0, 1.0) * size[0]).clamp(0.0, size[0] - 1.0);
        drawn = drawn.line(
            [x, 2.0],
            [x, size[1] - 2.0],
            1.5,
            LineCap::Round,
            crate::shell::color("#E8DCC8"),
        );
    }
    drawn
}
