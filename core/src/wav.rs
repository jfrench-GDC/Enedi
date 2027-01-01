//! One channel of 16-bit sound as a WAV file, which the table reads as it is.

pub fn encode(rate: u32, samples: &[i16]) -> Vec<u8> {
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

/// Where the last clear pause in a stretch of speech lies, as a place to cut it
/// between two words. A pause is a third of a second far quieter than the
/// loudest speech here. None when nobody has stopped for breath.
pub fn last_pause(rate: u32, samples: &[i16]) -> Option<usize> {
    let frame = (rate / 50).max(1) as usize;
    let loud: Vec<f64> = samples
        .chunks_exact(frame)
        .map(|part| {
            let power: f64 = part.iter().map(|sample| f64::from(*sample).powi(2)).sum();
            (power / frame as f64).sqrt()
        })
        .collect();
    let quiet = loud.iter().copied().fold(0.0, f64::max) * 0.06;
    let mut end = loud.len();
    while end > 0 {
        let start = loud[..end]
            .iter()
            .rposition(|level| *level > quiet)
            .map_or(0, |spoken| spoken + 1);
        // A pause at the very start has no words before it.
        if end - start >= 17 && start > 0 {
            return Some((start + end) * frame / 2);
        }
        end = start.saturating_sub(1);
    }
    None
}

#[cfg(test)]
#[test]
fn recording_encodes_mono_pcm_wav() {
    let output = encode(48_000, &[-32768, 0, 32767]);
    assert_eq!(&output[0..4], b"RIFF");
    assert_eq!(&output[8..16], b"WAVEfmt ");
    assert_eq!(&output[24..28], &48_000_u32.to_le_bytes());
    assert_eq!(&output[36..44], b"data\x06\x00\x00\x00");
    assert_eq!(&output[44..], &[0, 128, 0, 0, 255, 127]);
}

#[cfg(test)]
#[test]
fn speech_is_cut_in_the_middle_of_its_last_pause() {
    let speech = |seconds: f32| {
        (0..(16_000.0 * seconds) as i32).map(|n| if n % 40 < 20 { 8000 } else { -8000 })
    };
    let hush = |seconds: f32| (0..(16_000.0 * seconds) as i32).map(|n| (n % 5) as i16 * 20);
    let mut clip: Vec<i16> = speech(1.0).chain(hush(0.5)).chain(speech(1.0)).collect();
    assert_eq!(last_pause(16_000, &clip), Some(20_000));
    clip.extend(hush(0.1).chain(speech(1.0)));
    assert_eq!(
        last_pause(16_000, &clip),
        Some(20_000),
        "a short gap is not a pause"
    );
    assert_eq!(last_pause(16_000, &speech(2.0).collect::<Vec<_>>()), None);
    assert_eq!(
        last_pause(16_000, &hush(0.5).chain(speech(1.0)).collect::<Vec<_>>()),
        None
    );
    assert_eq!(last_pause(16_000, &[]), None);
}
