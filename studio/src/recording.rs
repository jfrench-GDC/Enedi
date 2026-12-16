//! Short, in-memory microphone capture for a reviewed composer draft.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{Arc, Mutex};

pub struct Recording {
    stream: cpal::Stream,
    samples: Arc<Mutex<Vec<i16>>>,
    error: Arc<Mutex<Option<String>>>,
    rate: u32,
    limit: usize,
    started: web_time::Instant,
}

impl Recording {
    pub fn start() -> Result<Self, String> {
        let device = cpal::default_host()
            .default_input_device()
            .ok_or("No microphone was found. Check the system input settings.")?;
        let supported = device
            .default_input_config()
            .map_err(|error| error.to_string())?;
        let config = supported.config();
        let channels = usize::from(config.channels);
        let rate = config.sample_rate.0;
        if channels == 0 || rate == 0 {
            return Err("The microphone reported an invalid input format.".into());
        }
        let limit = (rate as usize).saturating_mul(60).min(10 * 1024 * 1024);
        let samples = Arc::new(Mutex::new(Vec::new()));
        let error = Arc::new(Mutex::new(None));
        macro_rules! capture {
            ($format:ty, $scale:expr) => {{
                let samples = Arc::clone(&samples);
                let error_slot = Arc::clone(&error);
                device.build_input_stream(
                    &config,
                    move |data: &[$format], _| {
                        if let Ok(mut pcm) = samples.try_lock() {
                            let remaining = limit.saturating_sub(pcm.len());
                            pcm.extend(data.chunks_exact(channels).take(remaining).map(|frame| {
                                let mono =
                                    frame.iter().map(|sample| ($scale)(*sample)).sum::<f32>()
                                        / channels as f32;
                                (mono.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16
                            }));
                        }
                    },
                    move |failure| {
                        if let Ok(mut message) = error_slot.lock() {
                            *message = Some(failure.to_string());
                        }
                    },
                    None,
                )
            }};
        }
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => capture!(f32, |v| v),
            cpal::SampleFormat::I16 => capture!(i16, |v| f32::from(v) / 32768.0),
            cpal::SampleFormat::U16 => capture!(u16, |v| (f32::from(v) - 32768.0) / 32768.0),
            other => return Err(format!("Unsupported microphone format: {other}.")),
        }
        .map_err(|error| format!("Could not open the microphone: {error}"))?;
        stream
            .play()
            .map_err(|error| format!("Could not start recording: {error}"))?;
        Ok(Self {
            stream,
            samples,
            error,
            rate,
            limit,
            started: web_time::Instant::now(),
        })
    }

    pub fn finished(&self) -> bool {
        self.started.elapsed() >= std::time::Duration::from_secs(60)
            || self
                .samples
                .lock()
                .is_ok_and(|samples| samples.len() >= self.limit)
            || self.error.lock().is_ok_and(|error| error.is_some())
    }

    pub fn stop(self) -> Result<Vec<u8>, String> {
        drop(self.stream);
        if let Some(error) = self.error.lock().map_err(|_| "Recording failed.")?.take() {
            return Err(format!("Recording interrupted: {error}"));
        }
        let samples = self
            .samples
            .lock()
            .map_err(|_| "Could not read the recording.")?;
        if samples.is_empty() {
            return Err("No audio was captured. Check microphone permission and try again.".into());
        }
        Ok(wav(self.rate, &samples))
    }
}

fn wav(rate: u32, samples: &[i16]) -> Vec<u8> {
    let size = (samples.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(size as usize + 44);
    bytes.extend(b"RIFF");
    bytes.extend((size + 36).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16_u32.to_le_bytes()); // PCM format chunk size
    bytes.extend(1_u16.to_le_bytes()); // PCM format
    bytes.extend(1_u16.to_le_bytes()); // mono
    bytes.extend(rate.to_le_bytes());
    bytes.extend((rate * 2).to_le_bytes());
    bytes.extend(2_u16.to_le_bytes()); // bytes per frame
    bytes.extend(16_u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(size.to_le_bytes());
    for sample in samples {
        bytes.extend(sample.to_le_bytes());
    }
    bytes
}

#[cfg(test)]
#[test]
fn recording_encodes_mono_pcm_wav() {
    let output = wav(48_000, &[-32768, 0, 32767]);
    assert_eq!(&output[0..4], b"RIFF");
    assert_eq!(&output[8..16], b"WAVEfmt ");
    assert_eq!(&output[24..28], &48_000_u32.to_le_bytes());
    assert_eq!(&output[36..44], b"data\x06\x00\x00\x00");
    assert_eq!(&output[44..], &[0, 128, 0, 0, 255, 127]);
}
