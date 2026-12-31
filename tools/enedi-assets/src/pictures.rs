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
    if let Some(folder) = png.parent() {
        fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    map.save_png(png)
        .map_err(|e| format!("{}: {e}", png.display()))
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
}
