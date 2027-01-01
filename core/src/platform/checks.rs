//! Package reading, fingerprints, duplicate detection and review flags.
//! The deployed `shop` function asks these through `platform/services`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read};

use super::currency;
use serde_json::{json, Value};
use unicode_normalization::UnicodeNormalization;

use super::sign::sha256_hex;

pub const MAX_PACKAGE_BYTES: usize = 100 * 1024 * 1024;
const MAX_UNPACKED_BYTES: u64 = 300 * 1024 * 1024;
const MAX_FILES: usize = 2000;
const TEXT: &[&str] = &["yaml", "yml", "json", "md", "txt"];
const IMAGES: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];
const AUDIO: &[&str] = &["ogg", "mp3", "wav", "m4a", "aac", "flac", "webm"];
const PERMS: usize = 64;
const IGNORED_SMALL_FILE: u64 = 256;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rejected(pub String);

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Rejected {}

impl Rejected {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

#[derive(Clone, Debug)]
pub struct PackageFile {
    pub path: String,
    pub data: Vec<u8>,
    pub ext: String,
}

#[derive(Clone, Debug)]
pub struct Package {
    pub manifest: Value,
    pub files: Vec<PackageFile>,
    pub cover: Option<PackageFile>,
}

pub fn ext(path: &str) -> String {
    path.rsplit('.')
        .next()
        .filter(|e| *e != path && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or("")
        .to_ascii_lowercase()
}

pub fn allowed(ext: &str) -> bool {
    TEXT.contains(&ext) || IMAGES.contains(&ext) || AUDIO.contains(&ext)
}

pub fn clean_declarations(d: &Value) -> Result<Value, Rejected> {
    let owns = d.get("owns_rights").and_then(Value::as_bool) == Some(true);
    let ai_use = d
        .get("ai_use")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let ai_details = d
        .get("ai_details")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .take(2000)
        .collect::<String>();
    let sources = d
        .get("sources")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .chars()
        .take(4000)
        .collect::<String>();
    let credits_sources = d.get("credits_sources").and_then(Value::as_bool) == Some(true);
    let accepts_terms = d.get("accepts_terms").and_then(Value::as_bool) == Some(true);
    if !owns {
        return Err(Rejected::new(
            "Confirm you made this work or hold the rights to sell it.",
        ));
    }
    if !matches!(ai_use.as_str(), "none" | "assisted" | "generated") {
        return Err(Rejected::new("Say whether AI tools were used."));
    }
    if ai_use != "none" && ai_details.chars().count() < 10 {
        return Err(Rejected::new("Describe how AI tools were used."));
    }
    if !credits_sources {
        return Err(Rejected::new(
            "Confirm third-party material is credited under Sources.",
        ));
    }
    if !accepts_terms {
        return Err(Rejected::new("Accept the store content rules."));
    }
    Ok(json!({
        "owns_rights": owns,
        "ai_use": ai_use,
        "ai_details": ai_details,
        "sources": sources,
        "credits_sources": credits_sources,
        "accepts_terms": accepts_terms,
    }))
}

pub fn clean_credits(c: &Value) -> Value {
    let pick = |k: &str| {
        c.get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .chars()
            .take(200)
            .collect::<String>()
    };
    json!({
        "designer": pick("designer"),
        "author": pick("author"),
        "publisher": pick("publisher"),
        "developer": pick("developer"),
    })
}

/// The price a seller plans to ask, in the smallest unit of the currency they
/// chose. None given means free.
pub fn clean_price(body: &Value) -> Result<(i64, &'static str), Rejected> {
    let currency = match body.get("price_currency") {
        None | Some(Value::Null) => currency::fallback(),
        Some(code) => code
            .as_str()
            .and_then(currency::find)
            .ok_or_else(|| Rejected::new("The Shop does not know that currency."))?,
    };
    let price = match body.get("price_minor") {
        None | Some(Value::Null) => 0,
        Some(price) => price
            .as_i64()
            .filter(|minor| (0..=currency::MAX_PRICE_MINOR).contains(minor))
            .ok_or_else(|| Rejected::new("That planned price is not one the Shop can show."))?,
    };
    Ok((price, currency.code))
}

pub fn read_package(bytes: &[u8], kind: &str, item_id: &str) -> Result<Package, Rejected> {
    let cursor = Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|_| Rejected::new("The package is not a readable zip file."))?;
    let mut sizes = 0u64;
    let mut count = 0usize;
    let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|_| Rejected::new("The package is not a readable zip file."))?;
        count += 1;
        sizes += file.size();
        if count > MAX_FILES {
            return Err(Rejected::new(format!(
                "Packages hold at most {MAX_FILES} files."
            )));
        }
        if sizes > MAX_UNPACKED_BYTES {
            return Err(Rejected::new("The package is too large once unpacked."));
        }
        let name = file
            .name()
            .map_err(|_| Rejected::new("The package is not a readable zip file."))?
            .to_string();
        if name.ends_with('/') {
            continue;
        }
        // `sizes` has bounded this, and growing step by step needs far more memory.
        let mut data = Vec::with_capacity(file.size() as usize);
        file.read_to_end(&mut data)
            .map_err(|_| Rejected::new("The package is not a readable zip file."))?;
        entries.insert(name, data);
    }
    let Some(manifest_bytes) = entries.remove("enedi.json") else {
        return Err(Rejected::new("The package has no enedi.json manifest."));
    };
    let manifest: Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|_| Rejected::new("enedi.json is not valid JSON."))?;
    if manifest.get("kind").and_then(Value::as_str) != Some(kind)
        || manifest.get("item_id").and_then(Value::as_str) != Some(item_id)
    {
        return Err(Rejected::new(
            "The package does not match the item being submitted.",
        ));
    }
    crate::packages::dependencies(&manifest).map_err(Rejected::new)?;
    let mut files = Vec::new();
    for (path, data) in entries {
        if path.starts_with('/') || path.split('/').any(|p| p == ".." || p.is_empty()) {
            return Err(Rejected::new(format!("Unsafe path in package: {path}")));
        }
        let e = ext(&path);
        if !allowed(&e) {
            return Err(Rejected::new(format!(
                "Files of type .{} are not allowed ({path}).",
                if e.is_empty() { "(none)" } else { &e }
            )));
        }
        files.push(PackageFile { path, data, ext: e });
    }
    let main_name = manifest.get("main").and_then(Value::as_str).unwrap_or("");
    let main = files
        .iter()
        .find(|f| f.path == main_name && !f.path.contains('/'));
    let main_ext: &[&str] = if kind == "scenario" {
        &["yaml", "yml"]
    } else {
        &["json"]
    };
    if main.is_none_or(|f| !main_ext.contains(&f.ext.as_str())) {
        return Err(Rejected::new(if kind == "scenario" {
            "The package has no scenario YAML."
        } else {
            "The package has no rule set JSON."
        }));
    }
    let cover = manifest
        .get("cover")
        .and_then(Value::as_str)
        .and_then(|cover| files.iter().find(|file| file.path == cover))
        .cloned();
    Ok(Package {
        manifest,
        files,
        cover,
    })
}

fn fnv(text: &str, seed: u32) -> u32 {
    let mut h = 0x811c9dc5u32 ^ seed;
    for unit in text.encode_utf16() {
        h ^= u32::from(unit);
        h = h.wrapping_mul(0x01000193);
    }
    h
}

pub fn words(text: &str) -> Vec<String> {
    let mut folded = String::new();
    for ch in text.to_lowercase().nfkd() {
        if ch.is_ascii_alphanumeric() || ch.is_whitespace() {
            folded.push(ch);
        } else {
            folded.push(' ');
        }
    }
    folded
        .split_whitespace()
        .filter(|w| w.len() > 1)
        .map(str::to_string)
        .collect()
}

pub fn prose_of(text: &str, extension: &str) -> String {
    if extension == "json" {
        let mut out = Vec::new();
        fn walk(v: &Value, out: &mut Vec<String>) {
            match v {
                Value::String(s) if s.split_whitespace().count() >= 4 => out.push(s.clone()),
                Value::Array(items) => items.iter().for_each(|item| walk(item, out)),
                Value::Object(map) => map.values().for_each(|item| walk(item, out)),
                _ => {}
            }
        }
        match serde_json::from_str::<Value>(text) {
            Ok(value) => {
                walk(&value, &mut out);
                out.join("\n")
            }
            Err(_) => String::new(),
        }
    } else if extension != "yaml" && extension != "yml" {
        text.to_string()
    } else {
        text.lines()
            .map(|line| {
                let trimmed = line.trim_start();
                let without_dash = trimmed.strip_prefix("- ").unwrap_or(trimmed);
                if let Some((key, rest)) = without_dash.split_once(':') {
                    if key
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                        && key
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                    {
                        return rest.trim_start().to_string();
                    }
                }
                without_dash.to_string()
            })
            .filter(|line| line.split_whitespace().count() >= 4)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub fn minhash(tokens: &[String], k: usize) -> Option<Vec<u32>> {
    if tokens.len() < k + 10 {
        return None;
    }
    let mut sig = vec![0xffff_ffffu32; PERMS];
    for i in 0..=tokens.len() - k {
        let shingle = tokens[i..i + k].join(" ");
        for (p, slot) in sig.iter_mut().enumerate() {
            let seed = (p as u32).wrapping_mul(0x9e3779b1);
            let h = fnv(&shingle, seed);
            if h < *slot {
                *slot = h;
            }
        }
    }
    Some(sig)
}

pub fn similarity(a: Option<&[u32]>, b: Option<&[u32]>) -> f64 {
    let (Some(a), Some(b)) = (a, b) else {
        return 0.0;
    };
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let same = a.iter().zip(b).filter(|(x, y)| x == y).count();
    same as f64 / a.len() as f64
}

fn decode_image(file: &PackageFile) -> Option<(u32, u32, Vec<u8>)> {
    if file.ext == "png" {
        let mut decoder = png::Decoder::new(Cursor::new(&file.data));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().ok()?;
        let mut buf = vec![0; reader.output_buffer_size().unwrap_or(0)];
        let info = reader.next_frame(&mut buf).ok()?;
        let rgba = match info.color_type {
            png::ColorType::Rgba => buf[..info.buffer_size()].to_vec(),
            png::ColorType::Rgb => {
                let rgb = &buf[..info.buffer_size()];
                let mut out = Vec::with_capacity(rgb.len() / 3 * 4);
                for chunk in rgb.as_chunks::<3>().0 {
                    out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
                }
                out
            }
            png::ColorType::Grayscale => {
                let g = &buf[..info.buffer_size()];
                let mut out = Vec::with_capacity(g.len() * 4);
                for v in g {
                    out.extend_from_slice(&[*v, *v, *v, 255]);
                }
                out
            }
            png::ColorType::GrayscaleAlpha => {
                let ga = &buf[..info.buffer_size()];
                let mut out = Vec::with_capacity(ga.len() / 2 * 4);
                for chunk in ga.as_chunks::<2>().0 {
                    out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
                }
                out
            }
            _ => return None,
        };
        Some((info.width, info.height, rgba))
    } else if file.ext == "jpg" || file.ext == "jpeg" {
        let mut decoder = jpeg_decoder::Decoder::new(Cursor::new(&file.data));
        let pixels = decoder.decode().ok()?;
        let info = decoder.info()?;
        let rgba = match info.pixel_format {
            jpeg_decoder::PixelFormat::RGB24 => {
                let mut out = Vec::with_capacity(pixels.len() / 3 * 4);
                for chunk in pixels.as_chunks::<3>().0 {
                    out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
                }
                out
            }
            jpeg_decoder::PixelFormat::L8 => {
                let mut out = Vec::with_capacity(pixels.len() * 4);
                for v in pixels {
                    out.extend_from_slice(&[v, v, v, 255]);
                }
                out
            }
            _ => return None,
        };
        Some((u32::from(info.width), u32::from(info.height), rgba))
    } else {
        None
    }
}

pub fn dhash(file: &PackageFile) -> Option<String> {
    let (width, height, rgba) = decode_image(file)?;
    if width < 9 || height < 8 {
        return None;
    }
    let mut cells = [0f64; 9 * 8];
    for cy in 0..8 {
        let y0 = (cy * height as usize) / 8;
        let y1 = (((cy + 1) * height as usize) / 8).max(y0 + 1);
        for cx in 0..9 {
            let x0 = (cx * width as usize) / 9;
            let x1 = (((cx + 1) * width as usize) / 9).max(x0 + 1);
            let step_y = ((y1 - y0) / 16).max(1);
            let step_x = ((x1 - x0) / 16).max(1);
            let mut sum = 0f64;
            let mut n = 0f64;
            let mut y = y0;
            while y < y1 {
                let mut x = x0;
                while x < x1 {
                    let i = (y * width as usize + x) * 4;
                    if i + 2 < rgba.len() {
                        sum += 0.299 * f64::from(rgba[i])
                            + 0.587 * f64::from(rgba[i + 1])
                            + 0.114 * f64::from(rgba[i + 2]);
                        n += 1.0;
                    }
                    x += step_x;
                }
                y += step_y;
            }
            cells[cy * 9 + cx] = if n == 0.0 { 0.0 } else { sum / n };
        }
    }
    let mut bits = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            bits = (bits << 1) | u64::from(cells[y * 9 + x] > cells[y * 9 + x + 1]);
        }
    }
    Some(format!("{bits:016x}"))
}

pub fn hamming(a: &str, b: &str) -> u32 {
    let parse = |s: &str| u64::from_str_radix(s, 16).unwrap_or(0);
    (parse(a) ^ parse(b)).count_ones()
}

pub fn fingerprint(pkg: &Package) -> Value {
    let mut files = Vec::new();
    let mut images = Vec::new();
    let mut prose = String::new();
    for file in &pkg.files {
        files.push(json!({
            "path": file.path,
            "sha256": sha256_hex(&file.data),
            "bytes": file.data.len(),
        }));
        if IMAGES.contains(&file.ext.as_str()) {
            if let Some(hash) = dhash(file) {
                images.push(json!({"path": file.path, "dhash": hash}));
            }
        } else if TEXT.contains(&file.ext.as_str()) {
            let text = String::from_utf8_lossy(&file.data);
            prose.push_str(&prose_of(&text, &file.ext));
            prose.push('\n');
        }
    }
    let tokens = words(&prose);
    json!({
        "files": files,
        "images": images,
        "minhash": minhash(&tokens, 3),
        "words": tokens.len(),
        "preview": prose.chars().take(8000).collect::<String>(),
    })
}

fn minhash_of(value: &Value) -> Option<Vec<u32>> {
    value.as_array().map(|items| {
        items
            .iter()
            .filter_map(|v| v.as_u64().map(|n| n as u32))
            .collect()
    })
}

pub fn find_duplicates(fp: &Value, others: &[Value]) -> Vec<Value> {
    let mut mine = BTreeMap::new();
    if let Some(files) = fp.get("files").and_then(Value::as_array) {
        for file in files {
            let bytes = file.get("bytes").and_then(Value::as_u64).unwrap_or(0);
            if bytes >= IGNORED_SMALL_FILE {
                if let (Some(hash), Some(path)) = (
                    file.get("sha256").and_then(Value::as_str),
                    file.get("path").and_then(Value::as_str),
                ) {
                    mine.insert(hash.to_string(), path.to_string());
                }
            }
        }
    }
    let mine_images = fp
        .get("images")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mine_minhash = minhash_of(fp.get("minhash").unwrap_or(&Value::Null));
    let mut out = Vec::new();
    for other in others {
        let o = other.get("fingerprint").cloned().unwrap_or(json!({}));
        let mut same_files = Vec::new();
        if let Some(files) = o.get("files").and_then(Value::as_array) {
            for file in files {
                if let Some(hash) = file.get("sha256").and_then(Value::as_str) {
                    if let Some(path) = mine.get(hash) {
                        same_files.push(path.clone());
                    }
                }
            }
        }
        let mut same_images = Vec::new();
        let other_images = o
            .get("images")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for a in &mine_images {
            let Some(ah) = a.get("dhash").and_then(Value::as_str) else {
                continue;
            };
            for b in &other_images {
                let Some(bh) = b.get("dhash").and_then(Value::as_str) else {
                    continue;
                };
                if hamming(ah, bh) <= 6 {
                    if let Some(path) = a.get("path").and_then(Value::as_str) {
                        same_images.push(path.to_string());
                    }
                    break;
                }
            }
        }
        let text = similarity(
            mine_minhash.as_deref(),
            minhash_of(o.get("minhash").unwrap_or(&Value::Null)).as_deref(),
        );
        if !same_files.is_empty() || !same_images.is_empty() || text >= 0.25 {
            let unique = |items: Vec<String>| {
                let set: BTreeSet<_> = items.into_iter().collect();
                set.into_iter().take(20).collect::<Vec<_>>()
            };
            out.push(json!({
                "source": other.get("source"),
                "key": other.get("key"),
                "title": other.get("title"),
                "same_files": unique(same_files),
                "similar_images": unique(same_images),
                "text_similarity": (text * 100.0).round() / 100.0,
            }));
        }
    }
    out.sort_by(|a, b| {
        let tb = b
            .get("text_similarity")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let ta = a
            .get("text_similarity")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        tb.partial_cmp(&ta)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                let lb = b
                    .get("same_files")
                    .and_then(Value::as_array)
                    .map(|v| v.len())
                    .unwrap_or(0);
                let la = a
                    .get("same_files")
                    .and_then(Value::as_array)
                    .map(|v| v.len())
                    .unwrap_or(0);
                lb.cmp(&la)
            })
    });
    out
}

pub fn seller_flags(seller: &Value, now_ms: i64) -> Value {
    let created = seller
        .get("created_at")
        .and_then(Value::as_str)
        .and_then(parse_rfc3339_ms);
    let days = created.map(|created| ((now_ms - created) / DAY_MS).max(0));
    let mut flags = Vec::new();
    if days.is_some_and(|days| days < 14) {
        let days = days.unwrap_or(0);
        flags.push(json!({
            "level": "medium",
            "code": "new_account",
            "message": format!("Account is {days} day{} old.", if days == 1 { "" } else { "s" }),
        }));
    }
    if seller.get("approved").and_then(Value::as_i64).unwrap_or(0) == 0 {
        flags.push(json!({
            "level": "info",
            "code": "first_listing",
            "message": "No approved listings yet.",
        }));
    }
    let rejected = seller.get("rejected").and_then(Value::as_i64).unwrap_or(0);
    if rejected > 0 {
        flags.push(json!({
            "level": "medium",
            "code": "past_rejections",
            "message": format!("{rejected} earlier submission(s) rejected or removed."),
        }));
    }
    let reports = seller.get("reports").and_then(Value::as_i64).unwrap_or(0);
    if reports > 0 {
        flags.push(json!({
            "level": "medium",
            "code": "past_reports",
            "message": format!("{reports} player report(s) on their listings."),
        }));
    }
    json!({"days": days, "flags": flags})
}

pub fn duplicate_flags(dupes: &[Value]) -> Vec<Value> {
    let mut flags = Vec::new();
    for d in dupes {
        let title = d.get("title").and_then(Value::as_str).unwrap_or("");
        let source = d.get("source").and_then(Value::as_str).unwrap_or("");
        let place = if source == "catalog" {
            format!("the built-in catalog ({title})")
        } else {
            format!("another seller's submission \"{title}\"")
        };
        let sim = d
            .get("text_similarity")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        if sim >= 0.5 {
            flags.push(json!({
                "level": "high",
                "code": "copied_text",
                "message": format!("Text closely matches {place} ({}%).", (sim * 100.0).round() as i64),
            }));
        } else if sim >= 0.25 {
            flags.push(json!({
                "level": "medium",
                "code": "similar_text",
                "message": format!("Text overlaps {place} ({}%).", (sim * 100.0).round() as i64),
            }));
        }
        let same_files = d
            .get("same_files")
            .and_then(Value::as_array)
            .map(|v| v.len())
            .unwrap_or(0);
        if same_files > 0 {
            flags.push(json!({
                "level": "high",
                "code": "same_files",
                "message": format!("{same_files} file(s) identical to {place}."),
            }));
        }
        let similar_images = d
            .get("similar_images")
            .and_then(Value::as_array)
            .map(|v| v.len())
            .unwrap_or(0);
        if similar_images > 0 {
            flags.push(json!({
                "level": "high",
                "code": "same_images",
                "message": format!("{similar_images} image(s) look like {place}."),
            }));
        }
    }
    flags
}

/// A rule set whose procedures do not compile is worth a look, not a refusal.
pub fn compile_flag(pkg: &Package) -> Option<Value> {
    if pkg.manifest["kind"] != "ruleset" {
        return None;
    }
    let main = pkg.manifest["main"].as_str()?;
    let file = pkg.files.iter().find(|file| file.path == main)?;
    let note = crate::packages::compile_note(std::str::from_utf8(&file.data).ok()?)?;
    Some(json!({
        "level": "medium",
        "code": "does_not_compile",
        "message": format!("Its procedures do not compile: {note}"),
    }))
}

pub const AI_PROMPT: &str = r#"You review community uploads for a tabletop RPG store. Sellers upload scenarios (adventures) or rule sets as YAML.
Your notes help a human moderator; you never decide alone. Watch for: copyrighted or trademarked settings, characters and rules text
(e.g. D&D, Warhammer, Call of Cthulhu, Pathfinder, Star Wars, Tolkien, published modules), content lifted from other works,
low-effort or incoherent AI-generated filler ("slop"), and broken or empty content. Original homages using generic fantasy tropes are fine.
Reply with JSON only: {"summary": string (2 sentences), "originality": "original"|"derivative"|"likely_copied"|"unclear",
"known_ip": string[] (protected names/works it uses), "ai_generated": "low"|"medium"|"high", "quality": 1-5,
"red_flags": string[] (short), "recommendation": "approve"|"review"|"reject"}"#;

/// What the AI reviewer is told about one submission.
pub fn ai_question(row: &Value, print: &Value) -> String {
    let count = |name: &str| print[name].as_array().map_or(0, Vec::len);
    let text = |name: &str| row.get(name).and_then(Value::as_str).unwrap_or("");
    format!(
        "Kind: {}\nTitle: {}\nSummary: {}\nCredits: {}\nSeller declarations: {}\n\
         Files: {} ({} images)\nContent excerpt:\n{}",
        text("kind"),
        text("title"),
        text("summary"),
        row["credits"],
        row["declarations"],
        count("files"),
        count("images"),
        print["preview"].as_str().unwrap_or(""),
    )
}

pub fn parse_ai_reply(content: &Value) -> Result<Value, String> {
    let text = if let Some(items) = content.as_array() {
        items
            .iter()
            .map(|c| c.get("text").and_then(Value::as_str).unwrap_or(""))
            .collect::<Vec<_>>()
            .join("")
    } else {
        content.as_str().unwrap_or("").to_string()
    };
    let start = text
        .find('{')
        .ok_or_else(|| "AI reply is not JSON.".to_string())?;
    let end = text
        .rfind('}')
        .map(|i| i + 1)
        .ok_or_else(|| "AI reply is not JSON.".to_string())?;
    if start >= end {
        return Err("AI reply is not JSON.".into());
    }
    let raw: Value =
        serde_json::from_str(&text[start..end]).map_err(|_| "AI reply is not JSON.".to_string())?;
    let one_of = |v: Option<&str>, set: &[&str], default: &str| {
        v.filter(|item| set.contains(item))
            .unwrap_or(default)
            .to_string()
    };
    let quality = match raw.get("quality") {
        Some(value) => {
            let number = value
                .as_f64()
                .or_else(|| value.as_i64().map(|n| n as f64))
                .or_else(|| value.as_u64().map(|n| n as f64))
                .unwrap_or(0.0);
            let number = if number == 0.0 { 3.0 } else { number };
            number.round().clamp(1.0, 5.0) as i64
        }
        None => 3,
    };
    Ok(json!({
        "summary": raw.get("summary").and_then(Value::as_str).unwrap_or("").chars().take(800).collect::<String>(),
        "originality": one_of(raw.get("originality").and_then(Value::as_str), &["original", "derivative", "likely_copied", "unclear"], "unclear"),
        "known_ip": raw.get("known_ip").and_then(Value::as_array).cloned().unwrap_or_default().into_iter().map(|v| json!(v.as_str().unwrap_or(&v.to_string()))).take(10).collect::<Vec<_>>(),
        "ai_generated": one_of(raw.get("ai_generated").and_then(Value::as_str), &["low", "medium", "high"], "medium"),
        "quality": quality,
        "red_flags": raw.get("red_flags").and_then(Value::as_array).cloned().unwrap_or_default().into_iter().map(|v| json!(v.as_str().unwrap_or(&v.to_string()))).take(8).collect::<Vec<_>>(),
        "recommendation": one_of(raw.get("recommendation").and_then(Value::as_str), &["approve", "review", "reject"], "review"),
    }))
}

pub fn ai_flags(ai: &Value, declarations: &Value) -> Vec<Value> {
    if ai.get("error").is_some() || ai.is_null() {
        return vec![json!({
            "level": "info",
            "code": "ai_unavailable",
            "message": "AI review notes unavailable; review by hand.",
        })];
    }
    let mut flags = Vec::new();
    match ai.get("originality").and_then(Value::as_str) {
        Some("likely_copied") => flags.push(json!({
            "level": "high",
            "code": "ai_copied",
            "message": "AI review thinks this copies existing published work.",
        })),
        Some("derivative") => flags.push(json!({
            "level": "medium",
            "code": "ai_derivative",
            "message": "AI review thinks this is derivative of existing work.",
        })),
        _ => {}
    }
    let known = ai
        .get("known_ip")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !known.is_empty() {
        let names: Vec<_> = known
            .iter()
            .take(5)
            .map(|v| v.as_str().unwrap_or("").to_string())
            .collect();
        flags.push(json!({
            "level": "high",
            "code": "known_ip",
            "message": format!("Mentions protected IP: {}.", names.join(", ")),
        }));
    }
    let generated = ai.get("ai_generated").and_then(Value::as_str);
    let declared = declarations
        .get("ai_use")
        .and_then(Value::as_str)
        .unwrap_or("");
    if generated == Some("high") && declared == "none" {
        flags.push(json!({
            "level": "high",
            "code": "undeclared_ai",
            "message": "Reads as AI-generated but the seller declared no AI use.",
        }));
    } else if generated == Some("high") {
        flags.push(json!({
            "level": "medium",
            "code": "ai_generated",
            "message": "Reads as largely AI-generated.",
        }));
    }
    if let Some(quality) = ai.get("quality").and_then(Value::as_i64) {
        if quality <= 2 {
            flags.push(json!({
                "level": "medium",
                "code": "low_quality",
                "message": format!("Quality rated {quality}/5."),
            }));
        }
    }
    if let Some(red) = ai.get("red_flags").and_then(Value::as_array) {
        for item in red.iter().take(5) {
            flags.push(json!({
                "level": "medium",
                "code": "ai_red_flag",
                "message": item.as_str().unwrap_or("").chars().take(300).collect::<String>(),
            }));
        }
    }
    flags
}

pub fn risk_of(flags: &[Value]) -> &'static str {
    if flags
        .iter()
        .any(|f| f.get("level").and_then(Value::as_str) == Some("high"))
    {
        "high"
    } else if flags
        .iter()
        .any(|f| f.get("level").and_then(Value::as_str) == Some("medium"))
    {
        "medium"
    } else {
        "low"
    }
}

fn parse_rfc3339_ms(text: &str) -> Option<i64> {
    let date = text.get(..10)?;
    let mut parts = date.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let mut ms = days_from_civil(year, month, day) * DAY_MS;
    let rest = text.get(10..).unwrap_or("");
    if rest.is_empty() {
        return Some(ms);
    }
    let rest = rest.strip_prefix('T').or_else(|| rest.strip_prefix(' '))?;
    let time = rest.split(['Z', '+', '-']).next().unwrap_or(rest);
    let mut time_parts = time.split(':');
    let hour: i64 = time_parts.next()?.parse().ok()?;
    let minute: i64 = time_parts.next().unwrap_or("0").parse().ok()?;
    let second_text = time_parts.next().unwrap_or("0");
    let second: i64 = second_text.split('.').next()?.parse().ok()?;
    if hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    ms += ((hour * 60 + minute) * 60 + second) * 1000;
    if let Some(offset) = rest.find(['+', '-']).filter(|at| *at > 0) {
        let sign = if rest.as_bytes()[offset] == b'+' {
            1
        } else {
            -1
        };
        let zone = rest[offset + 1..].trim_end_matches('Z');
        let digits: String = zone.chars().filter(|c| c.is_ascii_digit()).collect();
        let (zh, zm) = if digits.len() >= 4 {
            (
                digits[..2].parse::<i64>().ok()?,
                digits[2..4].parse::<i64>().ok()?,
            )
        } else if zone.contains(':') {
            let mut parts = zone.split(':');
            (
                parts.next()?.parse().ok()?,
                parts.next().unwrap_or("0").parse().ok()?,
            )
        } else {
            (zone.parse().ok()?, 0)
        };
        ms -= sign * ((zh * 60 + zm) * 60 * 1000);
    }
    Some(ms)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
