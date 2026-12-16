//! Shared voice bus. One cpal output stream stays open (FMOD/Wwise style);
//! each [`Voice`] is a slot mixed onto that bus. Opening or ending a voice
//! never creates or tears down a device stream, so beds and SFX do not glitch.

use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::audio::{Biquad, LoopSpan, ToneFilter, cross_gains};

struct Pcm {
    samples: Arc<Vec<f32>>,
    rate: u32,
    channels: usize,
}

fn cache() -> &'static Mutex<HashMap<String, Pcm>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Pcm>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn load(path: &Path) -> Result<Pcm, String> {
    let key = path.to_string_lossy().into_owned();
    if let Ok(guard) = cache().lock() {
        if let Some(pcm) = guard.get(&key) {
            return Ok(Pcm {
                samples: Arc::clone(&pcm.samples),
                rate: pcm.rate,
                channels: pcm.channels,
            });
        }
    }
    let pcm = decode(path)?;
    if let Ok(mut guard) = cache().lock() {
        guard.insert(
            key,
            Pcm {
                samples: Arc::clone(&pcm.samples),
                rate: pcm.rate,
                channels: pcm.channels,
            },
        );
    }
    Ok(pcm)
}

fn decode(path: &Path) -> Result<Pcm, String> {
    let file =
        File::open(path).map_err(|_| "The file could not be read for a filter.".to_string())?;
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
        .map_err(|_| "This file can't take a filter. Playback stays unfiltered.".to_string())?;
    let mut format = probed.format;
    let track = format
        .default_track()
        .ok_or_else(|| "This file has no audio to filter.".to_string())?;
    let track_id = track.id;
    let rate = track.codec_params.sample_rate.unwrap_or(44_100).max(8_000);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|_| "This file can't take a filter. Playback stays unfiltered.".to_string())?;
    let mut interleaved = Vec::new();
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
        let width = spec.channels.count().max(1).min(8);
        if channels == 0 {
            channels = width;
        }
        let mut buffer = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buffer.copy_interleaved_ref(decoded);
        let samples = buffer.samples();
        let wide = spec.channels.count().max(1);
        let frames = samples.len() / wide;
        for frame in 0..frames {
            for channel in 0..channels {
                let source = channel.min(wide - 1);
                interleaved.push(samples[frame * wide + source]);
            }
        }
    }
    if interleaved.is_empty() || channels == 0 {
        return Err("This file has no audio to filter.".into());
    }
    Ok(Pcm {
        samples: Arc::new(interleaved),
        rate,
        channels,
    })
}

struct Shared {
    samples: Arc<Vec<f32>>,
    file_rate: f32,
    device_rate: f32,
    frame: AtomicU64,
    playing: AtomicBool,
    ended: AtomicBool,
    filter: AtomicU32,
    cutoff: AtomicU32,
    resonance: AtomicU32,
    gain: AtomicU32,
    rate: AtomicU32,
    looping: AtomicBool,
    start: AtomicU32,
    end: AtomicU32,
    crossfade: AtomicU32,
    fade_in: AtomicU32,
    fade_out: AtomicU32,
    laps: AtomicU32,
    channels: usize,
}

fn bits(value: f32) -> u32 {
    value.to_bits()
}

fn unbits(slot: &AtomicU32) -> f32 {
    f32::from_bits(slot.load(Ordering::Relaxed))
}

fn frame_bits(value: f64) -> u64 {
    value.to_bits()
}

fn unframe(slot: &AtomicU64) -> f64 {
    f64::from_bits(slot.load(Ordering::Relaxed))
}

impl Shared {
    fn retune(&self, span: LoopSpan, level: f32, speed: f32) {
        let kind = match span.filter {
            ToneFilter::Off => 0,
            ToneFilter::Low => 1,
            ToneFilter::High => 2,
            ToneFilter::Band => 3,
        };
        self.filter.store(kind, Ordering::Relaxed);
        self.cutoff.store(bits(span.cutoff), Ordering::Relaxed);
        self.resonance
            .store(bits(span.resonance), Ordering::Relaxed);
        self.gain.store(
            bits((span.gain * level).clamp(0.0, crate::audio::GAIN_MAX)),
            Ordering::Relaxed,
        );
        self.rate.store(bits(speed.max(0.25)), Ordering::Relaxed);
        self.looping.store(span.looping, Ordering::Relaxed);
        self.start.store(bits(span.start), Ordering::Relaxed);
        self.end.store(bits(span.end), Ordering::Relaxed);
        self.crossfade
            .store(bits(span.crossfade.max(0.0)), Ordering::Relaxed);
        self.fade_in
            .store(bits(span.fade_in.max(0.0)), Ordering::Relaxed);
        self.fade_out
            .store(bits(span.fade_out.max(0.0)), Ordering::Relaxed);
    }

    /// Mix this voice into `data` (additive). Silent when paused or ended.
    fn mix_into(&self, data: &mut [f32], device_channels: usize, biquads: &mut [Biquad]) {
        if !self.playing.load(Ordering::Relaxed) {
            return;
        }
        let samples = self.samples.as_slice();
        let file_channels = self.channels.max(1);
        let frames = (samples.len() / file_channels).max(1) as f64;
        let file_rate = self.file_rate.max(1.0);
        let speed = unbits(&self.rate).max(0.25);
        let step = f64::from(self.file_rate / self.device_rate.max(1.0)) * f64::from(speed);
        let mut pos = unframe(&self.frame);
        let gain = unbits(&self.gain);
        let looping = self.looping.load(Ordering::Relaxed);
        let start = f64::from(unbits(&self.start).clamp(0.0, 1.0)) * frames;
        let end = f64::from(unbits(&self.end).clamp(0.0, 1.0)) * frames;
        let end = end.max(start + 1.0);
        let region = (end - start).max(1.0);
        let lead =
            (f64::from(unbits(&self.crossfade)) * f64::from(file_rate)).clamp(0.0, region * 0.5);
        let fade_in = f64::from(unbits(&self.fade_in));
        let fade_out = f64::from(unbits(&self.fade_out));
        let first = self.laps.load(Ordering::Relaxed) == 0;
        let device_channels = device_channels.max(1);
        let mut index = 0;
        while index < data.len() {
            if !self.playing.load(Ordering::Relaxed) {
                break;
            }
            let time = pos / f64::from(file_rate);
            let start_s = start / f64::from(file_rate);
            let end_s = end / f64::from(file_rate);
            let mut heard = [0.0f32; 8];
            for channel in 0..file_channels.min(8) {
                let sample = mixed(
                    samples,
                    pos,
                    start,
                    end,
                    lead,
                    looping,
                    channel,
                    file_channels,
                );
                let filtered = if channel < biquads.len() {
                    biquads[channel].process(sample)
                } else {
                    sample
                };
                let mut level = filtered;
                if first && fade_in > 0.05 {
                    let into = (time - start_s).max(0.0) as f32 / fade_in as f32;
                    level *= into.clamp(0.0, 1.0);
                }
                if !looping && fade_out > 0.05 {
                    let remain = (end_s - time).max(0.0) as f32 / fade_out as f32;
                    level *= remain.clamp(0.0, 1.0);
                }
                heard[channel] = level * gain;
            }
            mix_frame(
                &heard[..file_channels.min(8)],
                device_channels,
                &mut index,
                data,
            );
            pos += step;
            if looping && pos >= end {
                pos = start + lead.min(region * 0.5);
                self.laps.fetch_add(1, Ordering::Relaxed);
            } else if !looping && pos >= end {
                self.playing.store(false, Ordering::Relaxed);
                self.ended.store(true, Ordering::Relaxed);
                pos = end;
                break;
            }
        }
        self.frame.store(frame_bits(pos), Ordering::Relaxed);
    }
}

/// One file frame added onto the device buffer.
fn mix_frame(file: &[f32], device_channels: usize, index: &mut usize, data: &mut [f32]) {
    let file_channels = file.len().max(1);
    for dev in 0..device_channels {
        if *index >= data.len() {
            return;
        }
        let sample = if file_channels == 1 {
            file[0]
        } else if dev < file_channels {
            file[dev]
        } else {
            0.0
        };
        data[*index] += sample;
        *index += 1;
    }
}

fn mixed(
    samples: &[f32],
    pos: f64,
    start: f64,
    end: f64,
    lead: f64,
    looping: bool,
    channel: usize,
    channels: usize,
) -> f32 {
    if !looping || lead < 8.0 || pos < end - lead {
        return at(samples, pos, channel, channels);
    }
    let along = ((pos - (end - lead)) / lead).clamp(0.0, 1.0);
    let (out_gain, in_gain) = cross_gains(along);
    let incoming = start + (pos - (end - lead));
    at(samples, pos, channel, channels) * out_gain
        + at(samples, incoming, channel, channels) * in_gain
}

#[cfg(test)]
mod tests {
    use super::mix_frame;

    #[test]
    fn stereo_stays_split_and_mono_plays_in_both_speakers() {
        let mut data = [0.0f32; 4];
        let mut index = 0;
        mix_frame(&[0.5, -0.25], 2, &mut index, &mut data);
        mix_frame(&[0.8], 2, &mut index, &mut data);
        assert_eq!(data, [0.5, -0.25, 0.8, 0.8]);
    }

    #[test]
    fn voices_sum_on_the_bus() {
        let mut data = [0.1f32; 2];
        let mut index = 0;
        mix_frame(&[0.2], 2, &mut index, &mut data);
        assert!((data[0] - 0.3).abs() < 1e-4 && (data[1] - 0.3).abs() < 1e-4);
    }
}

fn at(samples: &[f32], frame: f64, channel: usize, channels: usize) -> f32 {
    let channels = channels.max(1);
    let frames = samples.len() / channels;
    if frames == 0 {
        return 0.0;
    }
    let frame = if frame.is_finite() {
        frame.max(0.0)
    } else {
        0.0
    };
    let index = (frame.floor() as usize).min(frames - 1);
    let next = (index + 1).min(frames - 1);
    let frac = (frame - index as f64) as f32;
    let channel = channel.min(channels - 1);
    let left = samples[index * channels + channel];
    let right = samples[next * channels + channel];
    left + (right - left) * frac
}

struct VoiceSlot {
    shared: Arc<Shared>,
    biquads: Vec<Biquad>,
    shaped: (u32, u32, u32),
}

struct Bus {
    voices: Arc<Mutex<Vec<VoiceSlot>>>,
    device_rate: f32,
}

fn bus() -> Result<&'static Bus, String> {
    static BUS: OnceLock<Bus> = OnceLock::new();
    static FAIL: OnceLock<String> = OnceLock::new();
    if let Some(bus) = BUS.get() {
        return Ok(bus);
    }
    if let Some(err) = FAIL.get() {
        return Err(err.clone());
    }
    match Bus::start() {
        Ok(started) => {
            let _ = BUS.set(started);
            Ok(BUS.get().expect("voice bus set"))
        }
        Err(err) => {
            let _ = FAIL.set(err.clone());
            Err(err)
        }
    }
}

impl Bus {
    fn start() -> Result<Self, String> {
        let voices = Arc::new(Mutex::new(Vec::<VoiceSlot>::new()));
        let mix = Arc::clone(&voices);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<f32, String>>();
        // cpal::Stream is !Sync on CoreAudio; park it on a dedicated owner thread
        // so the process-wide bus handle can live in a OnceLock.
        std::thread::Builder::new()
            .name("voice-bus".into())
            .spawn(move || match open_stream(mix) {
                Ok((stream, rate)) => {
                    let _ = ready_tx.send(Ok(rate));
                    // Hold the stream for the process lifetime.
                    std::thread::park();
                    drop(stream);
                }
                Err(err) => {
                    let _ = ready_tx.send(Err(err));
                }
            })
            .map_err(|_| "The voice bus thread would not start.".to_string())?;
        let device_rate = ready_rx
            .recv()
            .map_err(|_| "The voice bus failed to start.".to_string())??;
        Ok(Self {
            voices,
            device_rate,
        })
    }

    fn attach(&self, shared: Arc<Shared>) {
        let channels = shared.channels.max(1);
        if let Ok(mut slots) = self.voices.lock() {
            slots.push(VoiceSlot {
                shared,
                biquads: vec![Biquad::new(); channels],
                shaped: (99, 0, 0),
            });
        }
    }

    fn detach(&self, shared: &Arc<Shared>) {
        if let Ok(mut slots) = self.voices.lock() {
            slots.retain(|slot| !Arc::ptr_eq(&slot.shared, shared));
        }
    }
}

fn open_stream(voices: Arc<Mutex<Vec<VoiceSlot>>>) -> Result<(cpal::Stream, f32), String> {
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "No audio output is available for the filter.".to_string())?;
    let config = device
        .default_output_config()
        .map_err(|_| "The audio output would not open for the filter.".to_string())?;
    if config.sample_format() != cpal::SampleFormat::F32 {
        return Err("The audio output sample format can't take a filter.".into());
    }
    let device_rate = config.sample_rate().0 as f32;
    let device_channels = config.channels() as usize;
    let stream = device
        .build_output_stream(
            &config.into(),
            move |data: &mut [f32], _| {
                data.fill(0.0);
                let Ok(mut slots) = voices.lock() else {
                    return;
                };
                for slot in slots.iter_mut() {
                    let kind = slot.shared.filter.load(Ordering::Relaxed);
                    let cutoff = slot.shared.cutoff.load(Ordering::Relaxed);
                    let resonance = slot.shared.resonance.load(Ordering::Relaxed);
                    if (kind, cutoff, resonance) != slot.shaped {
                        let tone = match kind {
                            1 => ToneFilter::Low,
                            2 => ToneFilter::High,
                            3 => ToneFilter::Band,
                            _ => ToneFilter::Off,
                        };
                        for biquad in &mut slot.biquads {
                            biquad.set(
                                tone,
                                f32::from_bits(cutoff),
                                f32::from_bits(resonance),
                                slot.shared.file_rate,
                            );
                        }
                        slot.shaped = (kind, cutoff, resonance);
                    }
                    slot.shared
                        .mix_into(data, device_channels, &mut slot.biquads);
                }
                // Drop finished one-shots so the bus stays lean.
                slots.retain(|slot| {
                    slot.shared.playing.load(Ordering::Relaxed)
                        || !slot.shared.ended.load(Ordering::Relaxed)
                });
                for sample in data.iter_mut() {
                    *sample = sample.clamp(-1.0, 1.0);
                }
            },
            |err| eprintln!("voice bus: {err}"),
            None,
        )
        .map_err(|_| "The filter output would not start.".to_string())?;
    stream
        .play()
        .map_err(|_| "The filter output would not start.".to_string())?;
    Ok((stream, device_rate))
}

pub struct Voice {
    shared: Arc<Shared>,
    frames: f64,
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.shared.playing.store(false, Ordering::Relaxed);
        if let Ok(bus) = bus() {
            bus.detach(&self.shared);
        }
    }
}

impl Voice {
    pub fn open(
        path: &Path,
        span: LoopSpan,
        level: f32,
        speed: f32,
        at: f64,
    ) -> Result<Self, String> {
        let bus = bus()?;
        let pcm = load(path)?;
        let file_channels = pcm.channels.max(1);
        let frames = pcm.samples.len() as f64 / file_channels as f64;
        let start_frame = (at * f64::from(pcm.rate)).max(0.0);
        let shared = Arc::new(Shared {
            samples: Arc::clone(&pcm.samples),
            file_rate: pcm.rate as f32,
            device_rate: bus.device_rate,
            frame: AtomicU64::new(frame_bits(start_frame)),
            playing: AtomicBool::new(true),
            ended: AtomicBool::new(false),
            filter: AtomicU32::new(0),
            cutoff: AtomicU32::new(bits(1200.0)),
            resonance: AtomicU32::new(bits(0.7)),
            gain: AtomicU32::new(bits(1.0)),
            rate: AtomicU32::new(bits(1.0)),
            looping: AtomicBool::new(true),
            start: AtomicU32::new(bits(0.0)),
            end: AtomicU32::new(bits(1.0)),
            crossfade: AtomicU32::new(bits(0.0)),
            fade_in: AtomicU32::new(bits(0.0)),
            fade_out: AtomicU32::new(bits(0.0)),
            laps: AtomicU32::new(0),
            channels: file_channels,
        });
        shared.retune(span, level, speed);
        bus.attach(Arc::clone(&shared));
        Ok(Self { shared, frames })
    }

    pub fn retune(&self, span: LoopSpan, level: f32, speed: f32) {
        self.shared.retune(span, level, speed);
    }

    pub fn time(&self) -> f64 {
        let rate = f64::from(self.shared.file_rate).max(1.0);
        (unframe(&self.shared.frame) / rate).max(0.0)
    }

    pub fn duration(&self) -> f64 {
        self.frames / f64::from(self.shared.file_rate).max(1.0)
    }

    pub fn fraction(&self) -> f32 {
        let duration = self.duration();
        if duration <= 0.0 {
            0.0
        } else {
            (self.time() / duration).clamp(0.0, 1.0) as f32
        }
    }

    pub fn seek(&self, fraction: f32) {
        let frame = f64::from(fraction.clamp(0.0, 1.0)) * self.frames;
        self.shared
            .frame
            .store(frame_bits(frame), Ordering::Relaxed);
        self.shared.ended.store(false, Ordering::Relaxed);
        self.shared.playing.store(true, Ordering::Relaxed);
    }

    pub fn ended(&self) -> bool {
        self.shared.ended.load(Ordering::Relaxed)
    }

    pub fn pause(&self) {
        self.shared.playing.store(false, Ordering::Relaxed);
    }
}
