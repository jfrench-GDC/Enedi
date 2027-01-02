//! Compare two PNG screenshots. A changed pixel is a difference.
//!
//! Native Studio still writes PNGs from the ignored shoot_* tests. This is
//! what a later baseline check calls.

use std::fs;
use std::io::Cursor;
use std::path::Path;

use serde_json::json;

const USAGE: &str =
    "usage: enedi-check visual-diff before.png after.png [max-diff] [--report file.json]";

pub(super) struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

pub(super) fn decode(data: &[u8]) -> Result<Picture, String> {
    let mut reader = png::Decoder::new(Cursor::new(data))
        .read_info()
        .map_err(|err| format!("not a png: {err}"))?;
    let info = reader.info();
    if info.bit_depth != png::BitDepth::Eight
        || info.interlaced
        || !matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
    {
        return Err("only 8-bit rgb or rgba pngs".to_string());
    }
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| "the picture is too large".to_string())?;
    let mut raw = vec![0; size];
    let frame = reader
        .next_frame(&mut raw)
        .map_err(|err| format!("could not read the png: {err}"))?;
    raw.truncate(frame.buffer_size());
    let rgb = if frame.color_type == png::ColorType::Rgba {
        raw.as_chunks::<4>()
            .0
            .iter()
            .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
            .collect()
    } else {
        raw
    };
    Ok(Picture {
        width: frame.width,
        height: frame.height,
        rgb,
    })
}

/// Pictures of two sizes differ in every pixel of both.
pub fn different_pixels(left: &[u8], right: &[u8]) -> Result<u64, String> {
    let (a, b) = (decode(left)?, decode(right)?);
    if (a.width, a.height) != (b.width, b.height) {
        return Ok(
            u64::from(a.width) * u64::from(a.height) + u64::from(b.width) * u64::from(b.height)
        );
    }
    Ok(a.rgb
        .as_chunks::<3>()
        .0
        .iter()
        .zip(b.rgb.as_chunks::<3>().0.iter())
        .filter(|(one, other)| one != other)
        .count() as u64)
}

pub fn main(args: &[String]) -> Result<i32, String> {
    let mut files = Vec::new();
    let mut report = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if arg == "--report" {
            let Some(path) = rest.next() else {
                eprintln!("{USAGE}");
                return Ok(2);
            };
            report = Some(path);
        } else {
            files.push(arg);
        }
    }
    if files.len() < 2 || files.len() > 3 {
        eprintln!("{USAGE}");
        return Ok(2);
    }
    let limit: u64 = match files.get(2) {
        Some(text) => text
            .parse()
            .map_err(|_| format!("{text} is not a number of pixels"))?,
        None => 0,
    };
    let read = |path: &str| fs::read(path).map_err(|err| format!("{path}: {err}"));
    let count = different_pixels(&read(files[0])?, &read(files[1])?)?;
    if let Some(path) = report {
        let path = Path::new(path);
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder).map_err(|err| format!("{}: {err}", folder.display()))?;
        }
        let record =
            json!({"before": files[0], "after": files[1], "pixels_differ": count, "limit": limit});
        let text = serde_json::to_string_pretty(&record).map_err(|err| err.to_string())? + "\n";
        fs::write(path, text).map_err(|err| format!("{}: {err}", path.display()))?;
    }
    println!("{count} pixels differ");
    if count > limit {
        eprintln!("{count} pixels differ, limit is {limit}");
        return Ok(1);
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::{different_pixels, main};
    use crate::tempdir::TempDir;
    use std::fs;

    fn encode(width: u32, height: u32, colour: png::ColorType, pixels: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(colour);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(pixels).unwrap();
        writer.finish().unwrap();
        out
    }

    fn before() -> Vec<u8> {
        encode(2, 2, png::ColorType::Rgb, &[245, 232, 208].repeat(4))
    }

    fn changed() -> Vec<u8> {
        let mut pixels = [245, 232, 208].repeat(3);
        pixels.extend([133, 31, 27]);
        encode(2, 2, png::ColorType::Rgb, &pixels)
    }

    #[test]
    fn a_changed_pixel_is_caught_and_a_match_is_not() {
        assert_eq!(different_pixels(&before(), &before()), Ok(0));
        assert_eq!(different_pixels(&before(), &changed()), Ok(1));
        let clear = encode(2, 2, png::ColorType::Rgba, &[245, 232, 208, 9].repeat(4));
        assert_eq!(different_pixels(&before(), &clear), Ok(0));
        let wide = encode(3, 1, png::ColorType::Rgb, &[0; 9]);
        assert_eq!(different_pixels(&before(), &wide), Ok(7));
        assert!(different_pixels(&before(), b"not a picture").is_err());
        assert!(different_pixels(&before(), &before()[..50]).is_err());
    }

    #[test]
    fn a_report_records_the_pixel_count() {
        let dir = TempDir::new("visual").unwrap();
        let name = |file: &str| dir.path().join(file).display().to_string();
        let (left, right, report) = (name("before.png"), name("after.png"), name("out/diff.json"));
        fs::write(&left, before()).unwrap();
        fs::write(&right, changed()).unwrap();
        let args = [left, right, "--report".to_string(), report.clone()];
        assert_eq!(main(&args), Ok(1));
        let text = fs::read_to_string(&report).unwrap();
        let record: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(record["pixels_differ"], 1);
        let allowed = [args[0].clone(), args[1].clone(), "1".to_string()];
        assert_eq!(main(&allowed), Ok(0));
        assert_eq!(main(&args[..1]), Ok(2));
    }
}
