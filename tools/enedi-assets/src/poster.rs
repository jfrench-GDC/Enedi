//! The phone poster for the Studio film. The wide poster shrinks to a smudge on a phone, so narrow screens get a crop
//! of the 4K film instead: one place on the board with what it connects to, large enough to read.

use image::imageops;
use std::path::Path;
use std::process::Command;

const AT: &str = "27";
/// Left, top, width and height in the 3840 by 2160 frame.
const CROP: [u32; 4] = [1050, 820, 1200, 900];

pub fn make(site: &Path) -> Result<u64, String> {
    let film = site.join("assets/enedi/slipway-studio.mp4");
    let out = site.join("assets/enedi/studio-poster-mobile.jpg");
    let frame = Command::new("ffmpeg")
        .args(["-v", "error", "-ss", AT, "-i"])
        .arg(&film)
        .args(["-frames:v", "1", "-f", "image2pipe", "-c:v", "png", "-"])
        .output()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    if !frame.status.success() {
        return Err(format!(
            "ffmpeg: {}",
            String::from_utf8_lossy(&frame.stderr)
        ));
    }
    std::fs::write(&out, crop(&frame.stdout)?).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(std::fs::metadata(&out).map_err(|e| e.to_string())?.len())
}

fn crop(png: &[u8]) -> Result<Vec<u8>, String> {
    let frame = image::load_from_memory(png)
        .map_err(|e| format!("The film's frame: {e}"))?
        .to_rgb8();
    let [x, y, w, h] = CROP;
    if frame.width() < x + w || frame.height() < y + h {
        return Err(format!(
            "The film is {} by {}, too small for this crop",
            frame.width(),
            frame.height()
        ));
    }
    let part = imageops::crop_imm(&frame, x, y, w, h).to_image();
    let mut bytes = Vec::new();
    let mut encoder = jpeg_encoder::Encoder::new(&mut bytes, 84);
    encoder.set_progressive(true);
    encoder.set_optimized_huffman_tables(true);
    encoder
        .encode(&part, w as u16, h as u16, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| format!("JPEG: {e}"))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_fn(w, h, |x, _| {
            image::Rgb([if x < 1050 { 250 } else { 30 }, 20, 20])
        })
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
        out.into_inner()
    }

    #[test]
    fn the_poster_is_the_chosen_part_of_the_frame() {
        let made = image::load_from_memory(&crop(&png(3840, 2160)).unwrap())
            .unwrap()
            .to_rgb8();
        assert_eq!(made.dimensions(), (1200, 900));
        assert!(made.get_pixel(0, 0).0[0] < 60);
    }

    #[test]
    fn a_small_film_is_refused() {
        assert!(crop(&png(1920, 1080)).is_err());
    }
}
