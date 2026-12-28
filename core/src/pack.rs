//! PDF text extraction and pack classification for scenario import.
//!
//! Extraction keeps the text the PDF already contains. It does not invent a
//! title, a place, or a character. Classification names the review action for
//! a pack path. A scenario written from a pack is accepted only when
//! [`crate::content::import_scenario`] accepts it.
//!
//! Native Studio scan, commit, and blank-scenario create live in
//! [`crate::pack_launch`].

use crate::compiler::Diagnostic;
use serde_json::json;
use std::path::Path;

const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];
const AUDIO_EXT: &[&str] = &["ogg", "mp3", "wav", "m4a", "aac", "flac", "webm"];
const DOC_EXT: &[&str] = &["pdf", "txt", "md", "html", "docx"];

/// Extract text from a PDF file. A missing or unreadable file returns diagnostics.
pub fn extract_pdf_text(path: &str, max_chars: usize) -> String {
    match extract_pdf_text_inner(path, max_chars) {
        Ok(text) => json!({ "ok": true, "text": text }).to_string(),
        Err(diagnostics) => refused(diagnostics),
    }
}

/// Extract text from PDF bytes the host already read. The browser pack path
/// uses this so conversion stays in process.
pub fn extract_pdf_text_bytes(bytes: &[u8], max_chars: usize) -> String {
    match extract_pdf_bytes_inner(bytes, max_chars) {
        Ok(text) => json!({ "ok": true, "text": text }).to_string(),
        Err(diagnostics) => refused(diagnostics),
    }
}

fn extract_pdf_bytes_inner(bytes: &[u8], max_chars: usize) -> Result<String, Vec<Diagnostic>> {
    if !bytes.starts_with(b"%PDF") {
        return Err(vec![diagnostic(
            "/",
            "UNREADABLE",
            "this file is not a PDF. Nothing was extracted.",
        )]);
    }
    let text = pdf_extract::extract_text_from_mem(bytes).map_err(|err| {
        vec![diagnostic(
            "/",
            "UNREADABLE",
            format!("could not extract PDF text: {err} Nothing was extracted."),
        )]
    })?;
    let limit = if max_chars == 0 { 120_000 } else { max_chars };
    Ok(text.chars().take(limit).collect())
}

fn extract_pdf_text_inner(path: &str, max_chars: usize) -> Result<String, Vec<Diagnostic>> {
    let file = Path::new(path);
    if !file.is_file() {
        return Err(vec![diagnostic(
            "/",
            "UNREADABLE",
            format!("could not read PDF {path}. Nothing was extracted."),
        )]);
    }
    let bytes = std::fs::read(file).map_err(|err| {
        vec![diagnostic(
            "/",
            "UNREADABLE",
            format!("could not read PDF {path}: {err} Nothing was extracted."),
        )]
    })?;
    if !bytes.starts_with(b"%PDF") {
        return Err(vec![diagnostic(
            "/",
            "UNREADABLE",
            "this file is not a PDF. Nothing was extracted.",
        )]);
    }
    let text = pdf_extract::extract_text_from_mem(&bytes).map_err(|err| {
        vec![diagnostic(
            "/",
            "UNREADABLE",
            format!("could not extract PDF text: {err} Nothing was extracted."),
        )]
    })?;
    let limit = if max_chars == 0 { 120_000 } else { max_chars };
    Ok(text.chars().take(limit).collect())
}

/// Classify a pack path into the review action the importer already uses.
pub fn classify_path(rel: &str) -> String {
    let normalized = rel.replace('\\', "/");
    let parts: Vec<&str> = normalized
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    let name = parts.last().copied().unwrap_or(rel);
    let stem = Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(name);
    let ext = Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let folder = if parts.len() > 1 {
        parts[0].to_ascii_lowercase()
    } else {
        String::new()
    };
    let joined = parts
        .iter()
        .map(|part| part.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join("/");
    let mut action = "doc";
    let mut kind = "facts";
    let mut confidence: f64 = 0.55;
    let label = {
        let cleaned = stem.replace(['-', '_'], " ").trim().to_string();
        if cleaned.is_empty() {
            name.to_string()
        } else {
            cleaned
        }
    };
    if IMAGE_EXT.contains(&ext.as_str()) {
        action = "asset";
        kind = "art";
        confidence = 0.85;
        if joined.contains("portrait") || joined.contains("npc") {
            kind = "portraits";
        }
        if folder == "maps" || folder == "map" || joined.contains("map") {
            action = "location";
            kind = "locations";
            confidence = 0.8;
        } else if folder == "magic items"
            || folder == "magic-items"
            || folder == "items"
            || joined.contains("magic item")
        {
            action = "kit";
            kind = "items";
            confidence = 0.8;
        } else if joined.contains("monster") || joined.contains("enemy") {
            action = "kit";
            kind = "enemies";
            confidence = 0.75;
        }
    } else if AUDIO_EXT.contains(&ext.as_str()) {
        action = "asset";
        kind = "audio";
        confidence = 0.85;
        if joined.contains("puzzle") || folder.contains("music") {
            action = "puzzle";
            kind = "puzzles";
            confidence = 0.7;
        }
    } else if DOC_EXT.contains(&ext.as_str()) || ext.is_empty() {
        if folder == "magic items"
            || folder == "magic-items"
            || folder == "items"
            || joined.contains("magic item")
        {
            action = "kit";
            kind = "items";
            confidence = 0.75;
        } else if joined.contains("variant")
            || joined.contains("species")
            || joined.contains("race")
        {
            action = "kit";
            kind = "species";
            confidence = 0.7;
        } else if joined.contains("spell") {
            action = "kit";
            kind = "spells";
            confidence = 0.7;
        } else if folder == "maps" || folder == "map" {
            action = "location";
            kind = "locations";
            confidence = 0.65;
        } else if joined.contains("letter") || joined.contains("handout") {
            action = "fact";
            kind = "facts";
            confidence = 0.7;
        } else if joined.contains("puzzle") {
            action = "puzzle";
            kind = "puzzles";
            confidence = 0.7;
        } else if ext == "pdf" {
            action = "pdf";
            kind = "scenario";
            confidence = 0.9;
        } else {
            action = "doc";
            kind = "docs";
            confidence = 0.5;
        }
    }
    if matches!(folder.as_str(), "artwork" | "art" | "images" | "portraits")
        && IMAGE_EXT.contains(&ext.as_str())
    {
        action = "asset";
        kind = if folder.contains("portrait") {
            "portraits"
        } else {
            "art"
        };
        confidence = confidence.max(0.9);
    }
    json!({
        "ok": true,
        "action": action,
        "kind": kind,
        "confidence": confidence,
        "label": label,
        "path": rel,
    })
    .to_string()
}

/// Write a scenario only when the Rust reader accepts it.
pub fn accept_scenario(text: &str) -> String {
    crate::content::import_scenario(text)
}

fn diagnostic(path: &str, code: &'static str, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        path: path.to_string(),
        code,
        message: message.into(),
    }
}

fn refused(diagnostics: Vec<Diagnostic>) -> String {
    json!({
        "ok": false,
        "diagnostics": diagnostics,
    })
    .to_string()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::Value;

    fn parsed(text: &str) -> Value {
        serde_json::from_str(text).expect("report")
    }

    #[test]
    fn classify_path_maps_artwork_maps_and_pdfs() {
        let art = parsed(&classify_path("Artwork/hero.png"));
        assert_eq!(art["action"], "asset");
        assert_eq!(art["kind"], "art");
        let maps = parsed(&classify_path("Maps/Castle.png"));
        assert_eq!(maps["action"], "location");
        let pdf = parsed(&classify_path("adventure.pdf"));
        assert_eq!(pdf["action"], "pdf");
        assert_eq!(pdf["kind"], "scenario");
    }

    #[test]
    fn a_file_that_is_not_a_pdf_is_not_extracted() {
        let dir = std::env::temp_dir().join("enedi-pack-not-pdf");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("notes.txt");
        std::fs::write(&path, "not a pdf").unwrap();
        let report = parsed(&extract_pdf_text(path.to_str().unwrap(), 1000));
        assert_eq!(report["ok"], false);
        assert!(report.get("text").is_none());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn extract_pdf_text_keeps_the_words_the_file_already_wrote() {
        let dir = std::env::temp_dir().join("enedi-pack-pdf");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("ferry.pdf");
        std::fs::write(&path, lantern_ferry_pdf()).unwrap();
        let report = parsed(&extract_pdf_text(path.to_str().unwrap(), 1000));
        assert_eq!(report["ok"], true, "{report}");
        let text = report["text"].as_str().unwrap_or("");
        assert!(text.contains("Lantern Ferry"), "{text}");
        let _ = std::fs::remove_file(&path);
    }

    fn lantern_ferry_pdf() -> Vec<u8> {
        pdf("BT /F1 24 Tf 40 80 Td (Lantern Ferry) Tj ET\n")
    }

    /// A one-page PDF that writes each line under the last.
    pub fn pdf_of(lines: &[&str]) -> Vec<u8> {
        let rows: String = lines
            .iter()
            .map(|line| format!("({line}) Tj 0 -30 Td "))
            .collect();
        pdf(&format!("BT /F1 12 Tf 20 380 Td {rows}ET\n"))
    }

    fn pdf(stream: &str) -> Vec<u8> {
        let objects = [
            "1 0 obj<< /Type /Catalog /Pages 2 0 R >>endobj\n".to_string(),
            "2 0 obj<< /Type /Pages /Kids [3 0 R] /Count 1 >>endobj\n".to_string(),
            "3 0 obj<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 400] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>endobj\n".to_string(),
            format!(
                "4 0 obj<< /Length {} >>stream\n{stream}endstream\nendobj\n",
                stream.len()
            ),
            "5 0 obj<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>endobj\n".to_string(),
        ];
        let mut out = b"%PDF-1.1\n".to_vec();
        let mut offsets = Vec::new();
        for object in &objects {
            offsets.push(out.len());
            out.extend_from_slice(object.as_bytes());
        }
        let xref_at = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n", offsets.len() + 1).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets {
            out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        out
    }
}
