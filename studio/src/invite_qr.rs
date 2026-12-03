//! Compact QR pixels for guest invite URLs shown on the GM party panel.

use qrcode::QrCode;
use qrcode::types::Color;
use rune::Pixels;

/// Render a phone-scannable QR for a guest invite. Returns `None` when the URL
/// cannot encode (empty or larger than QR capacity).
pub fn pixels(url: &str) -> Option<Pixels> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let code = QrCode::new(url.as_bytes()).ok()?;
    let colors = code.to_colors();
    let modules = (colors.len() as f64).sqrt() as u32;
    if modules == 0 || (modules * modules) as usize != colors.len() {
        return None;
    }
    // Quiet zone + module scale keep phone cameras happy on a small plate.
    let quiet = 2u32;
    let scale = 4u32;
    let side = (modules + quiet * 2) * scale;
    let mut rgba = vec![255u8; (side * side * 4) as usize];
    for y in 0..modules {
        for x in 0..modules {
            if colors[(y * modules + x) as usize] != Color::Dark {
                continue;
            }
            let ox = (x + quiet) * scale;
            let oy = (y + quiet) * scale;
            for dy in 0..scale {
                for dx in 0..scale {
                    let i = (((oy + dy) * side + ox + dx) * 4) as usize;
                    rgba[i] = 14;
                    rgba[i + 1] = 13;
                    rgba[i + 2] = 12;
                    rgba[i + 3] = 255;
                }
            }
        }
    }
    Some(Pixels::from_rgba(side, side, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invite_qr_renders_private_join_urls() {
        let image = pixels("http://192.168.1.10:8000/join?k=guestToken").expect("qr");
        assert!(format!("{image:?}").contains("x"));
        assert!(super::pixels("").is_none());
    }
}
