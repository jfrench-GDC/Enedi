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
