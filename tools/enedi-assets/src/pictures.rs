//! Reading, resizing and writing the pictures the website uses.

use image::imageops::{self, FilterType};
use image::{DynamicImage, RgbImage, RgbaImage};
use regex::Regex;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Resolvers, Tree};
use std::fs;
use std::path::Path;

pub fn open(path: &Path) -> Result<RgbImage, String> {
    image::open(path)
        .map(|i| i.to_rgb8())
        .map_err(|e| format!("{}: {e}", path.display()))
}

pub fn resize(image: &RgbImage, width: u32) -> RgbImage {
    let height = (f64::from(image.height()) * f64::from(width) / f64::from(image.width())).round();
    imageops::resize(image, width, (height as u32).max(1), FilterType::Lanczos3)
}

/// Half the difference from a soft copy, added back where it is more than a trace.
pub fn sharpen(image: &RgbImage) -> RgbImage {
    let soft = imageops::blur(image, 1.0);
    let mut out = image.clone();
    for (o, s) in out.iter_mut().zip(soft.iter()) {
        let gap = i32::from(*o) - i32::from(*s);
        if gap.abs() > 2 {
            *o = (i32::from(*o) + gap * 50 / 100).clamp(0, 255) as u8;
        }
    }
    out
}

pub fn webp(image: DynamicImage, quality: f32) -> Result<Vec<u8>, String> {
    let mut config = webp::WebPConfig::new().map_err(|()| "WebP settings")?;
    config.quality = quality;
    config.method = 6;
    let (w, h) = (image.width(), image.height());
    let (layout, bytes) = if image.color().has_alpha() {
        (webp::PixelLayout::Rgba, image.into_rgba8().into_raw())
    } else {
        (webp::PixelLayout::Rgb, image.into_rgb8().into_raw())
    };
    let made = webp::Encoder::new(&bytes, layout, w, h)
        .encode_advanced(&config)
        .map_err(|e| format!("WebP: {e:?}"))?;
    Ok(made.to_vec())
}

/// An engraved mark on a near-black ground: the ground goes and the ink stays.
pub fn key_out(image: &RgbImage) -> RgbaImage {
    RgbaImage::from_fn(image.width(), image.height(), |x, y| {
        let [r, g, b] = image.get_pixel(x, y).0;
        let light = (f64::from(r.max(g).max(b)) - 34.0) / 70.0;
        image::Rgba([
            r,
            g,
            b,
            (light.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8,
        ])
    })
}

/// The app icon as a square PNG. The mark is ink with cut openings, so it sits on bone.
pub fn icon(svg: &Path, png: &Path, size: u32) -> Result<(), String> {
    folder_of(png)?;
    drawn(svg, size)?
        .save_png(png)
        .map_err(|e| format!("{}: {e}", png.display()))
}

fn folder_of(file: &Path) -> Result<(), String> {
    match file.parent() {
        Some(folder) => {
            fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))
        }
        None => Ok(()),
    }
}

/// The app icon for Windows: one file with a drawing for each size that it shows.
pub fn ico(svg: &Path, ico: &Path) -> Result<(), String> {
    const SIZES: [u32; 5] = [16, 32, 48, 64, 256];
    let mut pictures = Vec::new();
    for size in SIZES {
        let map = drawn(svg, size)?;
        // Windows has always read the small ones as plain pixels and the largest as a PNG.
        pictures.push(if size == 256 {
            map.encode_png().map_err(|e| e.to_string())?
        } else {
            plain(&map)
        });
    }
    let mut file = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    let mut start = 6 + 16 * SIZES.len() as u32;
    for (size, picture) in SIZES.iter().zip(&pictures) {
        // 0 stands for 256.
        let side = (size % 256) as u8;
        file.extend([side, side, 0, 0, 1, 0, 32, 0]);
        file.extend((picture.len() as u32).to_le_bytes());
        file.extend(start.to_le_bytes());
        start += picture.len() as u32;
    }
    file.extend(pictures.concat());
    folder_of(ico)?;
    fs::write(ico, file).map_err(|e| format!("{}: {e}", ico.display()))
}

/// Blue, green, red and alpha from the bottom line up, then an empty mask.
fn plain(map: &Pixmap) -> Vec<u8> {
    let (width, height) = (map.width(), map.height());
    let mut out = Vec::new();
    for word in [40, width, height * 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        out.extend(word.to_le_bytes());
    }
    for line in map.pixels().chunks(width as usize).rev() {
        for pixel in line {
            let c = pixel.demultiply();
            out.extend([c.blue(), c.green(), c.red(), c.alpha()]);
        }
    }
    out.resize(out.len() + (width.div_ceil(32) * 4 * height) as usize, 0);
    out
}

fn drawn(svg: &Path, size: u32) -> Result<Pixmap, String> {
    if !svg.is_file() {
        return Err(format!("missing app icon source: {}", svg.display()));
    }
    let source = fs::read_to_string(svg).map_err(|e| format!("{}: {e}", svg.display()))?;
    let head = Regex::new(r"<svg\b[^>]*>").map_err(|e| e.to_string())?;
    let end = head
        .find(&source)
        .ok_or_else(|| format!("could not place a bone ground behind {}", svg.display()))?
        .end();
    let ground = r##"<rect width="100%" height="100%" fill="#F5E8D0"/>"##;
    let wrapped = format!("{}{ground}{}", &source[..end], &source[end..]);
    let tree = Tree::from_str(&wrapped, &Options::default(), &Resolvers::default())
        .map_err(|e| format!("{}: {e}", svg.display()))?;
    let mut map = Pixmap::new(size, size).ok_or("The icon needs a size above zero")?;
    let fit = Transform::from_scale(
        size as f32 / tree.size().width(),
        size as f32 / tree.size().height(),
    );
    resvg::render(&tree, fit, &mut map.as_mut());
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    #[test]
    fn the_app_icon_is_a_square_picture_of_ink_on_bone() {
        let tmp = Scratch::new();
        let out = tmp.path().join("made/app-icon.png");
        icon(&crate::root().join("brand/enedi/app-icon.svg"), &out, 1024).unwrap();
        let made = image::open(&out).unwrap().to_rgba8();
        assert_eq!(made.dimensions(), (1024, 1024));
        let bone = [0xF5, 0xE8, 0xD0, 255];
        assert_eq!(made.get_pixel(0, 0).0, bone);
        assert_eq!(made.get_pixel(400, 400).0, bone);
        assert_eq!(made.get_pixel(512, 512).0, [0x18, 0x15, 0x11, 255]);
    }

    #[test]
    fn a_missing_icon_source_is_refused_and_writes_nothing() {
        let tmp = Scratch::new();
        let out = tmp.path().join("app-icon.png");
        let error = icon(&tmp.path().join("missing.svg"), &out, 64).unwrap_err();
        assert!(error.contains("missing app icon source"), "{error}");
        assert!(!out.exists());
    }

    #[test]
    fn a_file_that_is_no_drawing_is_refused() {
        let tmp = Scratch::new();
        let bad = tmp.path().join("bad.svg");
        fs::write(&bad, "not a drawing").unwrap();
        assert!(icon(&bad, &tmp.path().join("out.png"), 64).is_err());
    }

    #[test]
    fn packaging_uses_the_current_app_icon() {
        let script =
            fs::read_to_string(crate::root().join("packaging/macos/build-app.sh")).unwrap();
        assert!(!script.contains("icon.svg.png"));
        assert!(script.contains("brand/enedi/app-icon.svg"));
        assert!(script.contains("enedi-assets"));
    }

    #[test]
    fn dark_ground_goes_and_ink_stays() {
        let flat = RgbImage::from_fn(2, 1, |x, _| {
            image::Rgb(if x == 0 { [20, 10, 5] } else { [200, 180, 150] })
        });
        let keyed = key_out(&flat);
        assert_eq!(keyed.get_pixel(0, 0).0[3], 0);
        assert_eq!(keyed.get_pixel(1, 0).0, [200, 180, 150, 255]);
    }

    #[test]
    fn a_webp_opens_again_at_its_size() {
        let flat = RgbImage::from_pixel(100, 50, image::Rgb([90, 30, 20]));
        let bytes = webp(resize(&flat, 40).into(), 82.0).unwrap();
        let back = image::load_from_memory(&bytes).unwrap().to_rgb8();
        assert_eq!(back.dimensions(), (40, 20));
        assert!(back.get_pixel(20, 10).0[0].abs_diff(90) < 6);
    }

    #[test]
    fn a_windows_icon_holds_each_size_where_its_list_says() {
        let tmp = Scratch::new();
        let path = tmp.path().join("made/Enedi.ico");
        ico(&crate::root().join("brand/enedi/app-icon.svg"), &path).unwrap();
        let file = fs::read(&path).unwrap();
        assert_eq!(file[..6], [0, 0, 1, 0, 5, 0]);
        let word = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        let mut end = 6 + 16 * 5;
        for (n, size) in [16, 32, 48, 64, 0].into_iter().enumerate() {
            let entry = 6 + 16 * n;
            assert_eq!(file[entry], size);
            assert_eq!(word(entry + 12), end);
            end += word(entry + 8);
            if size > 0 {
                let side = usize::from(size);
                // A heading, the pixels, and a mask whose lines end on four bytes.
                let mask = side.div_ceil(32) * 4 * side;
                assert_eq!(word(entry + 8), 40 + side * side * 4 + mask);
                // The corner is the bone ground: blue, green, red, alpha.
                let corner = word(entry + 12) + 40;
                assert_eq!(file[corner..corner + 4], [208, 232, 245, 255]);
            }
        }
        assert_eq!(end, file.len());
        assert!(file[word(6 + 64 + 12)..].starts_with(b"\x89PNG"));
    }
}
