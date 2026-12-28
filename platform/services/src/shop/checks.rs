//! Package reading, fingerprints, declarations, and review flags.
//! Port of `platform/functions/shop/checks.mjs`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};

pub const MAX_PACKAGE_BYTES: u64 = 100 * 1024 * 1024;
const MAX_UNPACKED_BYTES: u64 = 300 * 1024 * 1024;
const MAX_FILES: usize = 2000;
const TEXT: &[&str] = &["yaml", "yml", "json", "md", "txt"];
const IMAGES: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];
const AUDIO: &[&str] = &["ogg", "mp3", "wav", "m4a", "aac", "flac", "webm"];
const IGNORED_SMALL_FILE: u64 = 256;
const PERMS: usize = 64;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected(pub String);

impl Rejected {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Rejected {}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn ext(path: &str) -> String {
    path.rsplit_once('.')
        .map(|(_, e)| e)
        .filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric()) && !e.is_empty())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn allowed(ext: &str) -> bool {
    TEXT.contains(&ext) || IMAGES.contains(&ext) || AUDIO.contains(&ext)
}

fn is_text(ext: &str) -> bool {
    TEXT.contains(&ext)
}

fn is_image(ext: &str) -> bool {
    IMAGES.contains(&ext)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Declarations {
    pub owns_rights: bool,
    pub ai_use: String,
    pub ai_details: String,
    pub sources: String,
    pub credits_sources: bool,
    pub accepts_terms: bool,
}

pub fn clean_declarations(d: &Value) -> Result<Declarations, Rejected> {
    let owns_rights = d.get("owns_rights").and_then(Value::as_bool) == Some(true);
    let ai_use = d.get("ai_use").map(value_to_string).unwrap_or_default();
    let ai_details = d
        .get("ai_details")
        .map(value_to_string)
        .unwrap_or_default()
        .trim()
        .chars()
        .take(2000)
        .collect::<String>();
    let sources = d
        .get("sources")
        .map(value_to_string)
        .unwrap_or_default()
        .trim()
        .chars()
        .take(4000)
        .collect::<String>();
    let credits_sources = d.get("credits_sources").and_then(Value::as_bool) == Some(true);
    let accepts_terms = d.get("accepts_terms").and_then(Value::as_bool) == Some(true);
    let out = Declarations {
        owns_rights,
        ai_use,
        ai_details,
        sources,
        credits_sources,
        accepts_terms,
    };
    if !out.owns_rights {
        return Err(Rejected::new(
            "Confirm you made this work or hold the rights to sell it.",
        ));
    }
    if !matches!(out.ai_use.as_str(), "none" | "assisted" | "generated") {
        return Err(Rejected::new("Say whether AI tools were used."));
    }
    if out.ai_use != "none" && out.ai_details.chars().count() < 10 {
        return Err(Rejected::new("Describe how AI tools were used."));
    }
    if !out.credits_sources {
        return Err(Rejected::new(
            "Confirm third-party material is credited under Sources.",
        ));
    }
    if !out.accepts_terms {
        return Err(Rejected::new("Accept the store content rules."));
    }
    Ok(out)
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credits {
    pub designer: String,
    pub author: String,
    pub publisher: String,
    pub developer: String,
}

pub fn clean_credits(c: &Value) -> Credits {
    let pick = |k: &str| {
        c.get(k)
            .map(value_to_string)
            .unwrap_or_default()
            .trim()
            .chars()
            .take(200)
            .collect::<String>()
    };
    Credits {
        designer: pick("designer"),
        author: pick("author"),
        publisher: pick("publisher"),
        developer: pick("developer"),
    }
}

#[derive(Debug, Clone)]
pub struct PackageFile {
    pub path: String,
    pub data: Vec<u8>,
    pub ext: String,
}

#[derive(Debug, Clone)]
pub struct Package {
    pub manifest: Value,
    pub files: Vec<PackageFile>,
    pub cover: Option<PackageFile>,
}

pub fn read_package(bytes: &[u8], kind: &str, item_id: &str) -> Result<Package, Rejected> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| Rejected::new("The package is not a readable zip file."))?;
    let mut sizes = 0u64;
    let mut count = 0usize;
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|_| Rejected::new("The package is not a readable zip file."))?;
        count += 1;
        sizes += entry.size();
        if count > MAX_FILES {
            return Err(Rejected::new(format!(
                "Packages hold at most {MAX_FILES} files."
            )));
        }
        if sizes > MAX_UNPACKED_BYTES {
            return Err(Rejected::new("The package is too large once unpacked."));
        }
        let name = entry
            .name()
            .map_err(|_| Rejected::new("The package is not a readable zip file."))?
            .to_string();
        if name.ends_with('/') {
            continue;
        }
        let mut data = Vec::new();
        entry
            .read_to_end(&mut data)
            .map_err(|_| Rejected::new("The package is not a readable zip file."))?;
        entries.push((name, data));
    }
    let manifest_bytes = entries
        .iter()
        .find(|(path, _)| path == "enedi.json")
        .map(|(_, data)| data.as_slice())
        .ok_or_else(|| Rejected::new("The package has no enedi.json manifest."))?;
    let manifest: Value = serde_json::from_slice(manifest_bytes)
        .map_err(|_| Rejected::new("enedi.json is not valid JSON."))?;
    let manifest_kind = manifest.get("kind").and_then(Value::as_str).unwrap_or("");
    let manifest_item = manifest
        .get("item_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    if manifest_kind != kind || manifest_item != item_id {
        return Err(Rejected::new(
            "The package does not match the item being submitted.",
        ));
    }
    let main_name = manifest.get("main").and_then(Value::as_str).unwrap_or("");
    if main_name.is_empty() {
        return Err(Rejected::new(if kind == "scenario" {
            "The package has no scenario YAML."
        } else {
            "The package has no rule set JSON."
        }));
    }
    let parsed = enedi_core::packages::parse_manifest(&manifest).map_err(Rejected::new)?;
    enedi_core::packages::check_compatibility(&parsed).map_err(Rejected::new)?;
    let mut files = Vec::new();
    for (path, data) in entries {
        if path == "enedi.json" {
            continue;
        }
        if path.starts_with('/') || path.split('/').any(|p| p == ".." || p.is_empty()) {
            return Err(Rejected::new(format!("Unsafe path in package: {path}")));
        }
        let e = ext(&path);
        if !allowed(&e) {
            let shown = if e.is_empty() { "(none)" } else { e.as_str() };
            return Err(Rejected::new(format!(
                "Files of type .{shown} are not allowed ({path})."
            )));
        }
        files.push(PackageFile { path, data, ext: e });
    }
    let main = files
        .iter()
        .find(|f| f.path == main_name && !f.path.contains('/'));
    let main_ext: &[&str] = if kind == "scenario" {
        &["yaml", "yml"]
    } else {
        &["json"]
    };
    if main
        .map(|f| !main_ext.contains(&f.ext.as_str()))
        .unwrap_or(true)
    {
        return Err(Rejected::new(if kind == "scenario" {
            "The package has no scenario YAML."
        } else {
            "The package has no rule set JSON."
        }));
    }
    let cover = manifest
        .get("cover")
        .and_then(Value::as_str)
        .and_then(|cover_path| files.iter().find(|f| f.path == cover_path).cloned());
    Ok(Package {
        manifest,
        files,
        cover,
    })
}

fn fnv(s: &str, seed: u32) -> u32 {
    let mut h = 0x811c9dc5 ^ seed;
    for unit in s.encode_utf16() {
        h ^= unit as u32;
        h = h.wrapping_mul(0x01000193);
    }
    h
}

pub fn words(text: &str) -> Vec<String> {
    let lowered = text.to_lowercase();
    let mut cleaned = String::new();
    for ch in lowered.chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch.is_whitespace() {
            cleaned.push(ch);
        } else {
            cleaned.push(' ');
        }
    }
    cleaned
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
                Value::String(s) => {
                    if s.split_whitespace().count() >= 4 {
                        out.push(s.clone());
                    }
                }
                Value::Array(items) => items.iter().for_each(|item| walk(item, out)),
                Value::Object(map) => map.values().for_each(|item| walk(item, out)),
                _ => {}
            }
        }
        match serde_json::from_str::<Value>(text) {
            Ok(v) => {
                walk(&v, &mut out);
                return out.join("\n");
            }
            Err(_) => return String::new(),
        }
    }
    if extension != "yaml" && extension != "yml" {
        return text.to_string();
    }
    text.lines()
        .map(|line| {
            let stripped = strip_yaml_key(line);
            strip_yaml_dash(&stripped)
        })
        .filter(|line| line.split_whitespace().count() >= 4)
        .collect::<Vec<_>>()
        .join("\n")
}

fn strip_yaml_key(line: &str) -> String {
    let trimmed_start = line.len() - line.trim_start().len();
    let rest = &line[trimmed_start..];
    let rest = rest.strip_prefix("- ").unwrap_or(rest).trim_start();
    // `[A-Za-z_][\w-]*:\s*`
    let mut chars = rest.chars();
    let Some(first) = chars.next() else {
        return line.to_string();
    };
    if !(first.is_ascii_alphabetic() || first == '_') {
        return line.to_string();
    }
    let mut idx = first.len_utf8();
    for ch in chars {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            idx += ch.len_utf8();
        } else {
            break;
        }
    }
    let after = &rest[idx..];
    if let Some(after_colon) = after.strip_prefix(':') {
        after_colon.trim_start().to_string()
    } else {
        line.to_string()
    }
}

fn strip_yaml_dash(line: &str) -> String {
    let trimmed = line.trim_start();
    trimmed.strip_prefix("- ").unwrap_or(trimmed).to_string()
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
    if a.len() != b.len() {
        return 0.0;
    }
    let same = a.iter().zip(b.iter()).filter(|(x, y)| x == y).count();
    same as f64 / a.len() as f64
}

fn decode_image(file: &PackageFile) -> Option<(u32, u32, Vec<u8>)> {
    if file.ext != "png" && file.ext != "jpg" && file.ext != "jpeg" {
        return None;
    }
    let img = image::load_from_memory(&file.data).ok()?;
    let rgba = img.to_rgba8();
    Some((rgba.width(), rgba.height(), rgba.into_raw()))
}

pub fn dhash(file: &PackageFile) -> Option<String> {
    let (width, height, rgba) = decode_image(file)?;
    if width < 9 || height < 8 {
        return None;
    }
    let mut cells = [0f64; 9 * 8];
    for cy in 0..8 {
        let y0 = (cy * height as usize) / 8;
        let y1 = ((cy + 1) * height as usize) / 8;
        let y1 = y1.max(y0 + 1);
        for cx in 0..9 {
            let x0 = (cx * width as usize) / 9;
            let x1 = ((cx + 1) * width as usize) / 9;
            let x1 = x1.max(x0 + 1);
            let step_y = ((y1 - y0) / 16).max(1);
            let step_x = ((x1 - x0) / 16).max(1);
            let mut sum = 0.0;
            let mut n = 0u32;
            let mut y = y0;
            while y < y1 {
                let mut x = x0;
                while x < x1 {
                    let i = (y * width as usize + x) * 4;
                    sum += 0.299 * rgba[i] as f64
                        + 0.587 * rgba[i + 1] as f64
                        + 0.114 * rgba[i + 2] as f64;
                    n += 1;
                    x += step_x;
                }
                y += step_y;
            }
            cells[cy * 9 + cx] = sum / n as f64;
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
    let Ok(aa) = u64::from_str_radix(a, 16) else {
        return 64;
    };
    let Ok(bb) = u64::from_str_radix(b, 16) else {
        return 64;
    };
    (aa ^ bb).count_ones()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FilePrint {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ImagePrint {
    pub path: String,
    pub dhash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Fingerprint {
    pub files: Vec<FilePrint>,
    pub images: Vec<ImagePrint>,
    pub minhash: Option<Vec<u32>>,
    pub words: usize,
    pub preview: String,
}

pub fn fingerprint(pkg: &Package) -> Fingerprint {
    let mut files = Vec::new();
    let mut images = Vec::new();
    let mut prose = String::new();
    for f in &pkg.files {
        let hash = sha256_hex(&f.data);
        files.push(FilePrint {
            path: f.path.clone(),
            sha256: hash,
            bytes: f.data.len() as u64,
        });
        if is_image(&f.ext) {
            if let Some(h) = dhash(f) {
                images.push(ImagePrint {
                    path: f.path.clone(),
                    dhash: h,
                });
            }
        } else if is_text(&f.ext) {
            let text = String::from_utf8_lossy(&f.data);
            prose.push_str(&prose_of(&text, &f.ext));
            prose.push('\n');
        }
    }
    let tokens = words(&prose);
    let preview: String = prose.chars().take(8000).collect();
    Fingerprint {
        files,
        images,
        minhash: minhash(&tokens, 3),
        words: tokens.len(),
        preview,
    }
}

#[derive(Debug, Clone)]
pub struct DuplicateSource {
    pub source: String,
    pub key: String,
    pub title: String,
    pub fingerprint: Fingerprint,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DuplicateHit {
    pub source: String,
    pub key: String,
    pub title: String,
    pub same_files: Vec<String>,
    pub similar_images: Vec<String>,
    pub text_similarity: f64,
}

pub fn find_duplicates(fp: &Fingerprint, others: &[DuplicateSource]) -> Vec<DuplicateHit> {
    let mine: HashMap<&str, &str> = fp
        .files
        .iter()
        .filter(|f| f.bytes >= IGNORED_SMALL_FILE)
        .map(|f| (f.sha256.as_str(), f.path.as_str()))
        .collect();
    let mut out = Vec::new();
    for other in others {
        let o = &other.fingerprint;
        let same_files: Vec<String> = o
            .files
            .iter()
            .filter_map(|f| mine.get(f.sha256.as_str()).map(|p| (*p).to_string()))
            .collect();
        let mut same_images = Vec::new();
        for a in &fp.images {
            for b in &o.images {
                if hamming(&a.dhash, &b.dhash) <= 6 {
                    same_images.push(a.path.clone());
                    break;
                }
            }
        }
        let text = similarity(fp.minhash.as_deref(), o.minhash.as_deref());
        if !same_files.is_empty() || !same_images.is_empty() || text >= 0.25 {
            let mut unique_files = unique(same_files);
            unique_files.truncate(20);
            let mut unique_images = unique(same_images);
            unique_images.truncate(20);
            out.push(DuplicateHit {
                source: other.source.clone(),
                key: other.key.clone(),
                title: other.title.clone(),
                same_files: unique_files,
                similar_images: unique_images,
                text_similarity: (text * 100.0).round() / 100.0,
            });
        }
    }
    out.sort_by(|a, b| {
        b.text_similarity
            .partial_cmp(&a.text_similarity)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.same_files.len().cmp(&a.same_files.len()))
    });
    out
}

fn unique(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Flag {
    pub level: String,
    pub code: String,
    pub message: String,
}

impl Flag {
    fn new(level: &str, code: &str, message: impl Into<String>) -> Self {
        Self {
            level: level.into(),
            code: code.into(),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SellerRecord {
    pub created_at: String,
    pub approved: i64,
    pub rejected: i64,
    pub reports: i64,
}

pub fn seller_flags(seller: &SellerRecord, now_ms: i64) -> (i64, Vec<Flag>) {
    let mut flags = Vec::new();
    let created = crate::time::parse_unix_ms(&seller.created_at).unwrap_or(now_ms);
    let days = (now_ms - created).div_euclid(DAY_MS);
    if days < 14 {
        let plural = if days == 1 { "" } else { "s" };
        flags.push(Flag::new(
            "medium",
            "new_account",
            format!("Account is {days} day{plural} old."),
        ));
    }
    if seller.approved == 0 {
        flags.push(Flag::new(
            "info",
            "first_listing",
            "No approved listings yet.",
        ));
    }
    if seller.rejected != 0 {
        flags.push(Flag::new(
            "medium",
            "past_rejections",
            format!(
                "{} earlier submission(s) rejected or removed.",
                seller.rejected
            ),
        ));
    }
    if seller.reports != 0 {
        flags.push(Flag::new(
            "medium",
            "past_reports",
            format!("{} player report(s) on their listings.", seller.reports),
        ));
    }
    (days, flags)
}

pub fn duplicate_flags(dupes: &[DuplicateHit]) -> Vec<Flag> {
    let mut flags = Vec::new();
    for d in dupes {
        let where_ = if d.source == "catalog" {
            format!("the built-in catalog ({})", d.title)
        } else {
            format!("another seller's submission \"{}\"", d.title)
        };
        if d.text_similarity >= 0.5 {
            flags.push(Flag::new(
                "high",
                "copied_text",
                format!(
                    "Text closely matches {where_} ({}%).",
                    (d.text_similarity * 100.0).round() as i64
                ),
            ));
        } else if d.text_similarity >= 0.25 {
            flags.push(Flag::new(
                "medium",
                "similar_text",
                format!(
                    "Text overlaps {where_} ({}%).",
                    (d.text_similarity * 100.0).round() as i64
                ),
            ));
        }
        if !d.same_files.is_empty() {
            flags.push(Flag::new(
                "high",
                "same_files",
                format!("{} file(s) identical to {where_}.", d.same_files.len()),
            ));
        }
        if !d.similar_images.is_empty() {
            flags.push(Flag::new(
                "high",
                "same_images",
                format!("{} image(s) look like {where_}.", d.similar_images.len()),
            ));
        }
    }
    flags
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AiNotes {
    pub error: Option<String>,
    pub summary: Option<String>,
    pub originality: Option<String>,
    pub known_ip: Option<Vec<String>>,
    pub ai_generated: Option<String>,
    pub quality: Option<f64>,
    pub red_flags: Option<Vec<String>>,
    pub recommendation: Option<String>,
}

pub fn ai_flags(ai: Option<&AiNotes>, declarations: &Declarations) -> Vec<Flag> {
    let Some(ai) = ai else {
        return vec![Flag::new(
            "info",
            "ai_unavailable",
            "AI review notes unavailable; review by hand.",
        )];
    };
    if ai.error.is_some() {
        return vec![Flag::new(
            "info",
            "ai_unavailable",
            "AI review notes unavailable; review by hand.",
        )];
    }
    let mut flags = Vec::new();
    match ai.originality.as_deref() {
        Some("likely_copied") => flags.push(Flag::new(
            "high",
            "ai_copied",
            "AI review thinks this copies existing published work.",
        )),
        Some("derivative") => flags.push(Flag::new(
            "medium",
            "ai_derivative",
            "AI review thinks this is derivative of existing work.",
        )),
        _ => {}
    }
    let known = ai.known_ip.clone().unwrap_or_default();
    if !known.is_empty() {
        flags.push(Flag::new(
            "high",
            "known_ip",
            format!(
                "Mentions protected IP: {}.",
                known.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
            ),
        ));
    }
    if ai.ai_generated.as_deref() == Some("high") && declarations.ai_use == "none" {
        flags.push(Flag::new(
            "high",
            "undeclared_ai",
            "Reads as AI-generated but the seller declared no AI use.",
        ));
    } else if ai.ai_generated.as_deref() == Some("high") {
        flags.push(Flag::new(
            "medium",
            "ai_generated",
            "Reads as largely AI-generated.",
        ));
    }
    if let Some(quality) = ai.quality {
        if quality <= 2.0 {
            flags.push(Flag::new(
                "medium",
                "low_quality",
                format!("Quality rated {}/5.", quality.round() as i64),
            ));
        }
    }
    for r in ai.red_flags.clone().unwrap_or_default().into_iter().take(5) {
        flags.push(Flag::new(
            "medium",
            "ai_red_flag",
            r.chars().take(300).collect::<String>(),
        ));
    }
    flags
}

pub fn risk_of(flags: &[Flag]) -> &'static str {
    if flags.iter().any(|f| f.level == "high") {
        "high"
    } else if flags.iter().any(|f| f.level == "medium") {
        "medium"
    } else {
        "low"
    }
}

pub const AI_PROMPT: &str = "You review community uploads for a tabletop RPG store. Sellers upload scenarios (adventures) or rule sets as YAML.\nYour notes help a human moderator; you never decide alone. Watch for: copyrighted or trademarked settings, characters and rules text\n(e.g. D&D, Warhammer, Call of Cthulhu, Pathfinder, Star Wars, Tolkien, published modules), content lifted from other works,\nlow-effort or incoherent AI-generated filler (\"slop\"), and broken or empty content. Original homages using generic fantasy tropes are fine.\nReply with JSON only: {\"summary\": string (2 sentences), \"originality\": \"original\"|\"derivative\"|\"likely_copied\"|\"unclear\",\n\"known_ip\": string[] (protected names/works it uses), \"ai_generated\": \"low\"|\"medium\"|\"high\", \"quality\": 1-5,\n\"red_flags\": string[] (short), \"recommendation\": \"approve\"|\"review\"|\"reject\"}";

pub fn parse_ai_reply(content: &Value) -> Result<AiNotes, serde_json::Error> {
    let text = if let Some(items) = content.as_array() {
        items
            .iter()
            .map(|c| c.get("text").and_then(Value::as_str).unwrap_or(""))
            .collect::<String>()
    } else if let Some(s) = content.as_str() {
        s.to_string()
    } else {
        content.to_string()
    };
    let start = text.find('{').unwrap_or(0);
    let end = text.rfind('}').map(|i| i + 1).unwrap_or(text.len());
    let raw: Value = serde_json::from_str(&text[start..end])?;
    let one_of = |v: Option<&str>, set: &[&str], default: &str| {
        v.filter(|x| set.contains(x)).unwrap_or(default).to_string()
    };
    let quality = raw
        .get("quality")
        .and_then(Value::as_f64)
        .or_else(|| raw.get("quality").and_then(Value::as_i64).map(|n| n as f64))
        .unwrap_or(0.0);
    let quality = if quality == 0.0 { 3.0 } else { quality };
    Ok(AiNotes {
        error: None,
        summary: Some(
            raw.get("summary")
                .map(value_to_string)
                .unwrap_or_default()
                .chars()
                .take(800)
                .collect(),
        ),
        originality: Some(one_of(
            raw.get("originality").and_then(Value::as_str),
            &["original", "derivative", "likely_copied", "unclear"],
            "unclear",
        )),
        known_ip: Some(
            raw.get("known_ip")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(value_to_string).take(10).collect())
                .unwrap_or_default(),
        ),
        ai_generated: Some(one_of(
            raw.get("ai_generated").and_then(Value::as_str),
            &["low", "medium", "high"],
            "medium",
        )),
        quality: Some(quality.clamp(1.0, 5.0).round()),
        red_flags: Some(
            raw.get("red_flags")
                .and_then(Value::as_array)
                .map(|a| a.iter().map(value_to_string).take(8).collect())
                .unwrap_or_default(),
        ),
        recommendation: Some(one_of(
            raw.get("recommendation").and_then(Value::as_str),
            &["approve", "review", "reject"],
            "review",
        )),
    })
}

pub fn verify_package_bytes(
    bytes: &[u8],
    expected_len: u64,
    expected_sha256: &str,
) -> Result<(), Rejected> {
    if bytes.len() as u64 != expected_len || sha256_hex(bytes) != expected_sha256 {
        return Err(Rejected::new(
            "The uploaded package does not match its checksum. Try submitting again.",
        ));
    }
    Ok(())
}
