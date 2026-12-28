//! The community store: sellers submit scenarios and rule sets for review,
//! admins approve them, and everyone can add approved work to their library.
//!
//! Packages are zips with an `enedi.json` manifest. The `shop` Neon Function
//! (platform/functions/shop) takes uploads, runs the automatic checks and
//! hands out download links; listings, a seller's own submissions and the
//! review queue are read through the Data API under row-level security.

use std::collections::BTreeSet;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use web_time::Instant;

use rune::TextEdit;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::model::{Book, Credits, Scenario, Studio, Surface};
use crate::platform::{self, Apply, Fail, Session};
#[cfg(not(feature = "native"))]
use crate::ureq;

const FRESH: Duration = Duration::from_secs(120);
const MAX_PACKAGE: usize = 100 * 1024 * 1024;
const MAX_UNPACKED: u64 = 300 * 1024 * 1024;
const MAX_FILES: usize = 2000;
/// What the store accepts inside a package. PDFs and web pages stay out.
pub const ALLOWED: &[&str] = &[
    "yaml", "yml", "json", "md", "txt", "png", "jpg", "jpeg", "webp", "gif", "ogg", "mp3", "wav",
    "m4a", "aac", "flac", "webm",
];
const IMAGES: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];

pub const AI_USES: [(&str, &str); 3] = [
    ("none", "No AI"),
    ("assisted", "AI-assisted"),
    ("generated", "AI-generated"),
];
pub const REASONS: [(&str, &str); 6] = [
    ("copyright", "Copyrighted work"),
    ("stolen", "Stolen from another creator"),
    ("ai_slop", "Low-effort AI content"),
    ("offensive", "Offensive or harmful"),
    ("broken", "Broken or doesn't run"),
    ("other", "Something else"),
];

// ---- Rows ---------------------------------------------------------------------

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Listing {
    pub id: String,
    pub kind: String,
    pub item_id: String,
    pub title: String,
    pub summary: String,
    pub credits: Credits,
    pub version: i64,
    pub owner_name: String,
    pub package_bytes: i64,
    pub package_sha256: String,
    pub has_cover: bool,
    pub approved_at: Option<String>,
    pub listing_key: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Submission {
    pub id: String,
    pub owner_id: String,
    pub owner_name: String,
    pub kind: String,
    pub item_id: String,
    pub title: String,
    pub summary: String,
    pub credits: Credits,
    pub declarations: Value,
    pub version: i64,
    pub status: String,
    pub risk: String,
    pub package_bytes: i64,
    pub cover_key: String,
    pub files: Value,
    pub review_note: String,
    pub reviewed_at: Option<String>,
    pub submitted_at: Option<String>,
    pub approved_at: Option<String>,
    pub created_at: String,
}

impl Submission {
    pub fn status_label(&self) -> &'static str {
        status_label(&self.status)
    }

    pub fn declared(&self, key: &str) -> String {
        match self.declarations.get(key) {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Bool(flag)) => {
                if *flag {
                    "Yes".into()
                } else {
                    "No".into()
                }
            }
            _ => String::new(),
        }
    }
}

pub fn status_label(status: &str) -> &'static str {
    match status {
        "pending" => "In review",
        "changes_requested" => "Changes requested",
        "approved" => "In the Shop",
        "rejected" => "Rejected",
        "removed" => "Removed from the Shop",
        "withdrawn" => "Withdrawn",
        "superseded" => "Replaced by a newer version",
        _ => "Not sent",
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Flag {
    pub level: String,
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Duplicate {
    pub source: String,
    pub key: String,
    pub title: String,
    pub same_files: Vec<String>,
    pub similar_images: Vec<String>,
    pub text_similarity: f64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Checks {
    pub submission_id: String,
    pub flags: Vec<Flag>,
    pub duplicates: Vec<Duplicate>,
    pub ai: Value,
    pub seller: Value,
    pub fingerprint: Value,
    pub ran_at: String,
}

impl Checks {
    pub fn preview(&self) -> String {
        self.fingerprint
            .get("preview")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Report {
    pub id: String,
    pub submission_id: String,
    pub reporter_id: String,
    pub reason: String,
    pub details: String,
    pub status: String,
    pub resolution: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Event {
    pub id: i64,
    pub submission_id: String,
    pub actor_id: String,
    pub action: String,
    pub note: String,
    pub at: String,
}

/// A community item added to this machine.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Installed {
    pub listing_key: String,
    pub submission_id: String,
    pub version: i64,
    pub kind: String,
    pub item_id: String,
    pub sha256: String,
    pub local_id: String,
    pub file: String,
    pub title: String,
}

// ---- State --------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewTab {
    Pending,
    Changes,
    Reports,
    Approved,
    Closed,
}

impl ReviewTab {
    pub const ALL: [ReviewTab; 5] = [
        ReviewTab::Pending,
        ReviewTab::Changes,
        ReviewTab::Reports,
        ReviewTab::Approved,
        ReviewTab::Closed,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ReviewTab::Pending => "To review",
            ReviewTab::Changes => "Changes requested",
            ReviewTab::Reports => "Reports",
            ReviewTab::Approved => "In the Shop",
            ReviewTab::Closed => "Rejected & removed",
        }
    }

    pub fn holds(self, status: &str) -> bool {
        match self {
            ReviewTab::Pending => status == "pending",
            ReviewTab::Changes => status == "changes_requested",
            ReviewTab::Approved => status == "approved",
            ReviewTab::Closed => matches!(status, "rejected" | "removed"),
            ReviewTab::Reports => false,
        }
    }
}

pub struct SubmitDraft {
    pub kind: String,
    pub item_id: String,
    pub title: TextEdit,
    pub summary: TextEdit,
    pub designer: TextEdit,
    pub author: TextEdit,
    pub publisher: TextEdit,
    pub developer: TextEdit,
    pub owns_rights: bool,
    pub ai_use: usize,
    pub ai_details: TextEdit,
    pub sources: TextEdit,
    pub credits_sources: bool,
    pub accepts_terms: bool,
    pub stage: String,
    pub error: String,
    pub sending: bool,
}

impl SubmitDraft {
    pub fn credits(&self) -> Credits {
        Credits {
            designer: self.designer.text.trim().to_string(),
            author: self.author.text.trim().to_string(),
            publisher: self.publisher.text.trim().to_string(),
            developer: self.developer.text.trim().to_string(),
        }
    }

    /// The declarations the store requires, or what is missing.
    pub fn declarations(&self) -> Result<Value, String> {
        if self.title.text.trim().is_empty() {
            return Err("Give it a title.".into());
        }
        if self.credits().is_empty() {
            return Err("Credit at least one designer or author.".into());
        }
        if !self.owns_rights {
            return Err("Confirm you made this work or hold the rights to sell it.".into());
        }
        let (ai_use, _) = AI_USES[self.ai_use.min(AI_USES.len() - 1)];
        if ai_use != "none" && self.ai_details.text.trim().chars().count() < 10 {
            return Err("Describe how AI tools were used.".into());
        }
        if !self.credits_sources {
            return Err("Confirm third-party material is credited under Sources.".into());
        }
        if !self.accepts_terms {
            return Err("Accept the store content rules.".into());
        }
        Ok(json!({
            "owns_rights": true,
            "ai_use": ai_use,
            "ai_details": self.ai_details.text.trim(),
            "sources": self.sources.text.trim(),
            "credits_sources": true,
            "accepts_terms": true,
        }))
    }
}

pub struct ReportDraft {
    pub submission_id: String,
    pub title: String,
    pub reason: Option<usize>,
    pub details: TextEdit,
    pub error: String,
    pub sending: bool,
}

pub struct Store {
    pub listings: Vec<Listing>,
    pub mine: Vec<Submission>,
    pub queue: Vec<Submission>,
    pub reports: Vec<Report>,
    pub installed: Vec<Installed>,
    /// Community listing open in the Shop inspector.
    pub pick: Option<String>,
    pub review_tab: ReviewTab,
    pub review_pick: Option<String>,
    pub checks: Option<Checks>,
    pub events: Vec<Event>,
    pub review_note: TextEdit,
    pub confirm: Option<String>,
    pub submit: Option<SubmitDraft>,
    pub report: Option<ReportDraft>,
    pub loading: bool,
    pub working: bool,
    pub note: String,
    pub review_message: String,
    fetched: Option<Instant>,
}

impl Store {
    pub fn new() -> Self {
        Self {
            listings: Vec::new(),
            mine: Vec::new(),
            queue: Vec::new(),
            reports: Vec::new(),
            installed: load_installed(),
            pick: None,
            review_tab: ReviewTab::Pending,
            review_pick: None,
            checks: None,
            events: Vec::new(),
            review_note: TextEdit::new(""),
            confirm: None,
            submit: None,
            report: None,
            loading: false,
            working: false,
            note: String::new(),
            review_message: String::new(),
            fetched: None,
        }
    }

    pub fn signed_out(&mut self) {
        let installed = std::mem::take(&mut self.installed);
        *self = Self::new();
        self.installed = installed;
    }

    /// The newest submission of one of your items, ignoring abandoned drafts.
    pub fn latest_mine(&self, kind: &str, item_id: &str) -> Option<&Submission> {
        self.mine
            .iter()
            .filter(|row| row.kind == kind && row.item_id == item_id && row.status != "draft")
            .max_by(|a, b| {
                a.version
                    .cmp(&b.version)
                    .then_with(|| a.created_at.cmp(&b.created_at))
            })
    }

    pub fn listing(&self, id: &str) -> Option<&Listing> {
        self.listings.iter().find(|row| row.id == id)
    }

    pub fn installed_for(&self, listing: &Listing) -> Option<&Installed> {
        self.installed
            .iter()
            .find(|row| row.listing_key == listing.listing_key)
    }

    pub fn reviewing(&self) -> Option<&Submission> {
        let id = self.review_pick.as_deref()?;
        self.queue.iter().find(|row| row.id == id)
    }

    pub fn pending_count(&self) -> usize {
        self.queue
            .iter()
            .filter(|row| row.status == "pending")
            .count()
    }

    pub fn open_reports(&self) -> usize {
        self.reports
            .iter()
            .filter(|row| row.status == "open")
            .count()
    }
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

// ---- Local files ----------------------------------------------------------------

fn installed_path() -> PathBuf {
    crate::hold::data_root().join("community.json")
}

fn load_installed() -> Vec<Installed> {
    if cfg!(test) {
        return Vec::new();
    }
    std::fs::read_to_string(installed_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_installed(rows: &[Installed]) {
    if cfg!(test) {
        return;
    }
    if let Ok(text) = serde_json::to_string_pretty(rows) {
        let path = installed_path();
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
}

/// Cached cover for a submission, downloaded from its signed link.
pub fn cover_path(submission_id: &str) -> Option<PathBuf> {
    if submission_id.is_empty()
        || !submission_id
            .chars()
            .all(|c| c.is_ascii_hexdigit() || c == '-')
    {
        return None;
    }
    Some(
        crate::hold::data_root()
            .join("platform-images")
            .join(format!("cover-{submission_id}.img")),
    )
}

pub fn cover(submission_id: &str, width: f32) -> Option<rune::Pixels> {
    cover_path(submission_id).and_then(|path| crate::pictures::open_at(&path, width))
}

fn ext(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// ---- Packages -------------------------------------------------------------------

pub struct Package {
    pub bytes: Vec<u8>,
    pub sha256: String,
    pub files: usize,
    pub skipped: Vec<String>,
}

struct Packer {
    files: Vec<(String, Vec<u8>)>,
    skipped: Vec<String>,
    names: BTreeSet<String>,
}

impl Packer {
    fn new() -> Self {
        Self {
            files: Vec::new(),
            skipped: Vec::new(),
            names: BTreeSet::new(),
        }
    }

    fn add(&mut self, name: String, bytes: Vec<u8>) {
        if self.names.insert(name.clone()) {
            self.files.push((name, bytes));
        }
    }

    fn add_file(&mut self, name: String, path: &Path) {
        if !ALLOWED.contains(&ext(&name).as_str()) {
            self.skipped.push(name);
            return;
        }
        if let Ok(bytes) = std::fs::read(path) {
            self.add(name, bytes);
        }
    }

    /// Every file under `dir`, named `prefix/relative/path`.
    fn add_dir(&mut self, dir: &Path, prefix: &str) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name.ends_with(".bak") || name.ends_with(".lock") {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                self.add_dir(&path, &format!("{prefix}/{name}"));
            } else {
                self.add_file(format!("{prefix}/{name}"), &path);
            }
        }
    }

    fn finish(self, manifest: Value) -> Result<Package, String> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        let fail = |err: &dyn std::fmt::Display| format!("Could not build the package: {err}");
        zip.start_file("enedi.json", options)
            .map_err(|e| fail(&e))?;
        zip.write_all(manifest.to_string().as_bytes())
            .map_err(|e| fail(&e))?;
        for (name, bytes) in &self.files {
            zip.start_file(name.as_str(), options)
                .map_err(|e| fail(&e))?;
            zip.write_all(bytes).map_err(|e| fail(&e))?;
        }
        let bytes = zip.finish().map_err(|e| fail(&e))?.into_inner();
        if bytes.len() > MAX_PACKAGE {
            return Err(
                "The package is over 100 MB. Remove large audio or art and try again.".into(),
            );
        }
        Ok(Package {
            sha256: sha256_hex(&bytes),
            files: self.files.len(),
            skipped: self.skipped,
            bytes,
        })
    }
}

/// `owner.yaml|name.png` references in a document: (start, end, owner, name).
pub fn picture_refs(text: &str) -> Vec<(usize, usize, String, String)> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let owner_char = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.');
    let name_char = |c: u8| {
        !c.is_ascii_whitespace() && !matches!(c, b'"' | b'\'' | b'|' | b',' | b']' | b'}' | b'\\')
    };
    let mut at = 0;
    while let Some(found) = text[at..].find('|') {
        let bar = at + found;
        at = bar + 1;
        let mut start = bar;
        while start > 0 && owner_char(bytes[start - 1]) {
            start -= 1;
        }
        let owner = &text[start..bar];
        if !(owner.ends_with(".yaml") || owner.ends_with(".yml")) || owner.len() < 6 {
            continue;
        }
        let mut end = bar + 1;
        while end < bytes.len() && name_char(bytes[end]) {
            end += 1;
        }
        let name = &text[bar + 1..end];
        if IMAGES.contains(&ext(name).as_str()) && !name.contains('/') {
            out.push((start, end, owner.to_string(), name.to_string()));
        }
    }
    out
}

/// Package a saved custom scenario: its YAML, the folders beside it, and any
/// art it borrows from elsewhere (copied in and pointed at the new copy).
pub fn package_scenario(scene: &Scenario) -> Result<Package, String> {
    if scene.file.is_empty() {
        return Err("Save the scenario before submitting it.".into());
    }
    let dir = crate::hold::scenarios_dir();
    let path = dir.join(&scene.file);
    let mut yaml = std::fs::read_to_string(&path)
        .map_err(|_| "Save the scenario before submitting it.".to_string())?;
    let stem = Path::new(&scene.file)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();
    let mut packer = Packer::new();
    let mut cover = None;
    for (start, end, owner, name) in picture_refs(&yaml).into_iter().rev() {
        let local = format!("{stem}.art/{name}");
        if owner != scene.file {
            if let Some(source) = crate::audio::picture_path(&owner, &name) {
                packer.add_file(local.clone(), &source);
                yaml.replace_range(start..end, &format!("{}|{name}", scene.file));
            }
        }
        if scene.art.ends_with(&format!("|{name}")) {
            cover = Some(local);
        }
    }
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(&format!("{stem}.")) && entry.path().is_dir() {
                packer.add_dir(&entry.path(), &name);
            }
        }
    }
    if let Some(found) = &cover {
        if !packer.names.contains(found) {
            if let Some((owner, name)) = scene.art.split_once('|') {
                if let Some(source) = crate::audio::picture_path(owner, name) {
                    packer.add_file(found.clone(), &source);
                }
            }
        }
    }
    packer.add(scene.file.clone(), yaml.into_bytes());
    packer.finish(json!({
        "format": 1,
        "kind": "scenario",
        "item_id": scene.id,
        "title": scene.title,
        "main": scene.file,
        "ruleset": scene.ruleset,
        "dependencies": [{ "kind": "ruleset", "item_id": scene.ruleset }],
        "cover": cover,
    }))
}

/// Package a saved custom rule set and the pictures it points at.
pub fn package_ruleset(book: &Book) -> Result<Package, String> {
    let file = format!("{}.json", book.id);
    let path = crate::hold::rulesets_dir().join(&file);
    let text = std::fs::read_to_string(&path)
        .map_err(|_| "Save the rule set before submitting it.".to_string())?;
    let mut packer = Packer::new();
    let mut cover = None;
    for (_, _, owner, name) in picture_refs(&text) {
        if let Some(source) = crate::audio::picture_path(&owner, &name) {
            let local = format!("{}.art/{name}", book.id);
            packer.add_file(local.clone(), &source);
            if book.art.ends_with(&format!("|{name}")) {
                cover = Some(local);
            }
        }
    }
    packer.add(file.clone(), text.into_bytes());
    packer.finish(json!({
        "format": 1,
        "kind": "ruleset",
        "item_id": book.id,
        "title": book.name,
        "main": file,
        "dependencies": [],
        "cover": cover,
    }))
}

// ---- Install --------------------------------------------------------------------

#[derive(Debug)]
pub struct Unpacked {
    pub manifest: Value,
    pub files: Vec<(String, Vec<u8>)>,
}

/// Open a downloaded package, refusing anything unsafe.
pub fn unpack(bytes: &[u8]) -> Result<Unpacked, String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| "The download is not a readable package.".to_string())?;
    if archive.len() > MAX_FILES + 1 {
        return Err("The package holds too many files.".into());
    }
    let mut total = 0u64;
    let mut manifest = None;
    let mut files = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|_| "The package is damaged.".to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|_| "The package has an unreadable file name.".to_string())?
            .into_owned();
        if name.starts_with('/')
            || name.contains('\\')
            || name.split('/').any(|part| part.is_empty() || part == "..")
        {
            return Err(format!("The package has an unsafe path ({name})."));
        }
        total += entry.size();
        if total > MAX_UNPACKED {
            return Err("The package is too large once unpacked.".into());
        }
        let mut data = Vec::with_capacity(entry.size() as usize);
        entry
            .read_to_end(&mut data)
            .map_err(|_| "The package is damaged.".to_string())?;
        if name == "enedi.json" {
            manifest = serde_json::from_slice::<Value>(&data).ok();
        } else if ALLOWED.contains(&ext(&name).as_str()) {
            files.push((name, data));
        }
    }
    let manifest = manifest
        .filter(|m| {
            m.get("main")
                .and_then(Value::as_str)
                .is_some_and(|main| !main.is_empty())
        })
        .ok_or("The package has no manifest.")?;
    Ok(Unpacked { manifest, files })
}

fn installed_package(row: &Installed) -> enedi_core::packages::InstalledPackage {
    enedi_core::packages::InstalledPackage {
        listing_key: row.listing_key.clone(),
        kind: row.kind.clone(),
        item_id: if row.item_id.is_empty() {
            row.local_id.clone()
        } else {
            row.item_id.clone()
        },
        version: row.version,
        sha256: row.sha256.clone(),
    }
}

/// Rulesets and scenarios already on this machine, for dependency checks.
pub fn available_packages(
    books: &[crate::model::Book],
    installed: &[Installed],
) -> Vec<enedi_core::packages::Available> {
    let mut out = Vec::new();
    for book in books {
        out.push(enedi_core::packages::Available {
            kind: "ruleset".into(),
            item_id: book.id.clone(),
            version: 0,
            catalog: book.built_in,
        });
    }
    for row in installed {
        let item_id = if row.item_id.is_empty() {
            row.local_id.clone()
        } else {
            row.item_id.clone()
        };
        if let Some(have) = out
            .iter_mut()
            .find(|have| have.kind == row.kind && have.item_id == item_id)
        {
            have.version = row.version;
            have.catalog = false;
        } else {
            out.push(enedi_core::packages::Available {
                kind: row.kind.clone(),
                item_id: item_id.clone(),
                version: row.version,
                catalog: false,
            });
        }
        if row.local_id != item_id
            && !out
                .iter()
                .any(|have| have.kind == row.kind && have.item_id == row.local_id)
        {
            out.push(enedi_core::packages::Available {
                kind: row.kind.clone(),
                item_id: row.local_id.clone(),
                version: row.version,
                catalog: false,
            });
        }
    }
    out
}

fn versions_dir(root: &Path, listing_key: &str, version: i64) -> PathBuf {
    root.join("community-packages")
        .join(listing_key.replace(['/', '\\', ':'], "_"))
        .join(version.to_string())
}

fn package_shelf() -> PathBuf {
    crate::hold::data_root()
}

fn copy_scenario_companions(
    scenarios: &Path,
    dest: &Path,
    file: &str,
    local_id: &str,
) -> Result<(), String> {
    let stem = Path::new(file)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(local_id);
    if let Ok(entries) = std::fs::read_dir(scenarios) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(&format!("{stem}.")) {
                copy_tree(&entry.path(), &dest.join(&name))?;
            }
        }
    }
    let path = scenarios.join(file);
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Ok(());
    };
    let journal = journal_file_name(&raw);
    if let Some(name) = journal {
        let source = scenarios.join(&name);
        if source.is_file() {
            copy_tree(&source, &dest.join(&name))?;
        }
    }
    Ok(())
}

fn journal_file_name(raw: &str) -> Option<String> {
    let value: Value = if raw.trim_start().starts_with('{') {
        serde_json::from_str(raw).ok()?
    } else {
        let yaml: serde_yaml::Value = serde_yaml::from_str(raw).ok()?;
        serde_json::to_value(yaml).ok()?
    };
    value
        .get("journal_file")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.contains('/') && !name.contains('\\'))
        .map(str::to_string)
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    if from.is_file() {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| format!("Could not keep the earlier copy: {err}"))?;
        }
        std::fs::copy(from, to).map_err(|err| format!("Could not keep the earlier copy: {err}"))?;
        return Ok(());
    }
    if !from.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(to).map_err(|err| format!("Could not keep the earlier copy: {err}"))?;
    for entry in
        std::fs::read_dir(from).map_err(|err| format!("Could not keep the earlier copy: {err}"))?
    {
        let entry = entry.map_err(|err| format!("Could not keep the earlier copy: {err}"))?;
        copy_tree(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}

fn snapshot_install(
    root: &Path,
    row: &Installed,
    scenarios: &Path,
    rulesets: &Path,
    art: &Path,
) -> Result<(), String> {
    let dest = versions_dir(root, &row.listing_key, row.version);
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::create_dir_all(&dest)
        .map_err(|err| format!("Could not keep the earlier copy: {err}"))?;
    if row.kind == "scenario" {
        copy_tree(&scenarios.join(&row.file), &dest.join(&row.file))?;
        copy_scenario_companions(scenarios, &dest, &row.file, &row.local_id)?;
    } else {
        copy_tree(&rulesets.join(&row.file), &dest.join(&row.file))?;
        if let Ok(entries) = std::fs::read_dir(art) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with(&format!("{}-", row.local_id)) {
                    copy_tree(&entry.path(), &dest.join("art").join(&name))?;
                }
            }
        }
    }
    let meta = serde_json::to_vec(row).unwrap_or_default();
    write_file(&dest.join("installed.json"), &meta)
}

fn restore_snapshot(
    root: &Path,
    row: &Installed,
    scenarios: &Path,
    rulesets: &Path,
    art: &Path,
) -> Result<(), String> {
    let src = versions_dir(root, &row.listing_key, row.version);
    if !src.is_dir() {
        return Err("There is no earlier copy of this package to restore.".into());
    }
    if row.kind == "scenario" {
        copy_tree(&src.join(&row.file), &scenarios.join(&row.file))?;
        if let Ok(entries) = std::fs::read_dir(&src) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name != row.file && name != "installed.json" {
                    copy_tree(&entry.path(), &scenarios.join(&name))?;
                }
            }
        }
    } else {
        copy_tree(&src.join(&row.file), &rulesets.join(&row.file))?;
        let art_src = src.join("art");
        if art_src.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&art_src) {
                for entry in entries.flatten() {
                    copy_tree(&entry.path(), &art.join(entry.file_name()))?;
                }
            }
        }
    }
    Ok(())
}

/// Validate, then write. A refused install leaves the previous copy unchanged.
pub fn apply_library_install(
    bytes: &[u8],
    sha256: &str,
    version: i64,
    listing_key: &str,
    submission_id: &str,
    title: &str,
    previous: Option<&Installed>,
    available: &[enedi_core::packages::Available],
    placement: &Placement,
    shelf: &Path,
    scenarios: &Path,
    rulesets: &Path,
    art: &Path,
) -> Result<Installed, String> {
    let package = unpack(bytes)?;
    let mut manifest = enedi_core::packages::parse_manifest(&package.manifest)?;
    if version >= 1 {
        manifest.version = version;
    }
    let current = previous.map(installed_package);
    enedi_core::packages::decide_install(&manifest, sha256, current.as_ref(), available)?;
    if let Some(previous) = previous {
        snapshot_install(shelf, previous, scenarios, rulesets, art)?;
        let pointer = versions_dir(shelf, listing_key, 0);
        std::fs::create_dir_all(&pointer)
            .map_err(|err| format!("Could not keep the earlier copy: {err}"))?;
        write_file(
            &pointer.join("previous.json"),
            &serde_json::to_vec(previous).unwrap_or_default(),
        )?;
    }
    let written = (|| {
        let file = if manifest.kind == "scenario" {
            install_scenario(&package, placement, scenarios)?
        } else {
            install_ruleset(&package, placement, rulesets, art)?
        };
        Ok::<_, String>(Installed {
            listing_key: listing_key.to_string(),
            submission_id: submission_id.to_string(),
            version: manifest.version,
            kind: manifest.kind.clone(),
            item_id: manifest.item_id.clone(),
            sha256: sha256.to_string(),
            local_id: placement.id.clone(),
            file,
            title: title.to_string(),
        })
    })();
    match written {
        Ok(row) => Ok(row),
        Err(err) => {
            if let Some(previous) = previous {
                let _ = restore_snapshot(shelf, previous, scenarios, rulesets, art);
            }
            Err(err)
        }
    }
}

fn studio_db() -> PathBuf {
    crate::hold::data_root().join("studio.sqlite")
}

fn catalog_package(kind: &str, item_id: &str) -> Installed {
    Installed {
        listing_key: format!("catalog:{kind}:{item_id}"),
        kind: kind.into(),
        item_id: item_id.into(),
        local_id: item_id.into(),
        version: 0,
        ..Installed::default()
    }
}

fn package_for_scenario(scene: &Scenario, installed: &[Installed]) -> Installed {
    installed
        .iter()
        .find(|row| row.kind == "scenario" && row.local_id == scene.id)
        .cloned()
        .unwrap_or_else(|| catalog_package("scenario", &scene.id))
}

fn package_for_ruleset(ruleset: &str, installed: &[Installed]) -> Installed {
    installed
        .iter()
        .find(|row| row.kind == "ruleset" && (row.local_id == ruleset || row.item_id == ruleset))
        .cloned()
        .unwrap_or_else(|| catalog_package("ruleset", ruleset))
}

fn campaign_id_for(scenario_id: &str) -> Result<String, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = scenario_id;
        return Err("Campaign package pins stay on this computer.".into());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let store = enedi_core::store::Store::open(studio_db().to_str().unwrap_or(""))?;
        let id = store
            .campaign_head("solo", scenario_id)?
            .unwrap_or_else(|| "solo".into());
        store.close().ok();
        Ok(id)
    }
}

/// Pin a started campaign from its scenario file, before the table loads it.
pub fn pin_started_file(file: &str, scenario_id: &str) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (file, scenario_id);
        return Ok(());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = crate::hold::scenarios_dir().join(file);
        let raw = std::fs::read_to_string(&path)
            .map_err(|_| format!("{file} is not in the scenario folder."))?;
        let value: Value = if raw.trim_start().starts_with('{') {
            serde_json::from_str(&raw).map_err(|err| err.to_string())?
        } else {
            let yaml: serde_yaml::Value =
                serde_yaml::from_str(&raw).map_err(|err| err.to_string())?;
            serde_json::to_value(yaml).map_err(|err| err.to_string())?
        };
        let ruleset = value
            .get("ruleset")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        pin_started_ids(scenario_id, &ruleset, &load_installed())
    }
}

/// Pin a started campaign to the copies on this machine. A later library
/// update does not change that pin.
pub fn pin_started_campaign(scene: &Scenario, installed: &[Installed]) -> Result<(), String> {
    pin_started_ids(&scene.id, &scene.ruleset, installed)
}

fn pin_started_ids(
    scenario_id: &str,
    ruleset: &str,
    installed: &[Installed],
) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (scenario_id, ruleset, installed);
        return Ok(());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let campaign_id = campaign_id_for(scenario_id)?;
        let mut store = enedi_core::store::Store::open(studio_db().to_str().unwrap_or(""))?;
        if store.load_campaign_package_pin(&campaign_id)?.is_some() {
            store.close().ok();
            return Ok(());
        }
        let scenario = installed
            .iter()
            .find(|row| row.kind == "scenario" && row.local_id == scenario_id)
            .cloned()
            .unwrap_or_else(|| catalog_package("scenario", scenario_id));
        let book = installed
            .iter()
            .find(|row| {
                row.kind == "ruleset" && (row.local_id == ruleset || row.item_id == ruleset)
            })
            .cloned()
            .unwrap_or_else(|| catalog_package("ruleset", ruleset));
        let pin = enedi_core::packages::decide_campaign_pin(
            &campaign_id,
            &installed_package(&scenario),
            &installed_package(&book),
        )?;
        store.pin_campaign_packages(&pin)?;
        store.close().ok();
        Ok(())
    }
}

pub fn campaign_pin_for(scene: &Scenario) -> Option<enedi_core::packages::CampaignPin> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = scene;
        return None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let campaign_id = campaign_id_for(&scene.id).ok()?;
        let store = enedi_core::store::Store::open(studio_db().to_str().unwrap_or("")).ok()?;
        let pin = store.load_campaign_package_pin(&campaign_id).ok().flatten();
        store.close().ok();
        pin
    }
}

pub fn upgrade_started_campaign(
    scene: &Scenario,
    installed: &[Installed],
    books: &[Book],
) -> Result<enedi_core::packages::CampaignPin, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (scene, installed, books);
        return Err("Campaign package pins stay on this computer.".into());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let campaign_id = campaign_id_for(&scene.id)?;
        let scenario = package_for_scenario(scene, installed);
        let ruleset = package_for_ruleset(&scene.ruleset, installed);
        let manifest = enedi_core::packages::parse_manifest(&json!({
            "format": 1,
            "kind": "scenario",
            "item_id": if scenario.item_id.is_empty() { scenario.local_id.clone() } else { scenario.item_id.clone() },
            "main": if scene.file.is_empty() { "scenario.yaml" } else { scene.file.as_str() },
            "version": scenario.version.max(1),
            "ruleset": scene.ruleset,
            "dependencies": [{ "kind": "ruleset", "item_id": scene.ruleset }],
        }))?;
        let mut store = enedi_core::store::Store::open(studio_db().to_str().unwrap_or(""))?;
        let pin = store.upgrade_campaign_packages(
            &campaign_id,
            &installed_package(&scenario),
            &installed_package(&ruleset),
            &available_packages(books, installed),
            &manifest,
            true,
        )?;
        store.close().ok();
        Ok(pin)
    }
}

pub fn rollback_started_campaign(
    scene: &Scenario,
) -> Result<enedi_core::packages::CampaignPin, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = scene;
        return Err("Campaign package pins stay on this computer.".into());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let campaign_id = campaign_id_for(&scene.id)?;
        let mut store = enedi_core::store::Store::open(studio_db().to_str().unwrap_or(""))?;
        let pin = store.rollback_campaign_packages(&campaign_id)?;
        store.close().ok();
        Ok(pin)
    }
}

/// Restore the previous library copy of an installed listing.
pub fn rollback_library_install(
    current: &Installed,
    shelf: &Path,
    scenarios: &Path,
    rulesets: &Path,
    art: &Path,
) -> Result<Installed, String> {
    let pointer = versions_dir(shelf, &current.listing_key, 0).join("previous.json");
    let previous: Installed = std::fs::read_to_string(&pointer)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .ok_or_else(|| "There is no earlier copy of this package to restore.".to_string())?;
    enedi_core::packages::decide_library_rollback(
        Some(&installed_package(current)),
        Some(&installed_package(&previous)),
    )?;
    restore_snapshot(shelf, &previous, scenarios, rulesets, art)?;
    Ok(previous)
}

fn safe_stem(raw: &str) -> String {
    let stem: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(60)
        .collect();
    if stem.is_empty() {
        "community".into()
    } else {
        stem
    }
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|err| format!("Could not write to your library: {err}"))?;
    }
    std::fs::write(path, bytes).map_err(|err| format!("Could not write to your library: {err}"))
}

/// Rewrite the top-level `id:` of a scenario document.
fn set_yaml_id(yaml: &str, id: &str) -> String {
    let mut done = false;
    yaml.lines()
        .map(|line| {
            if !done && line.starts_with("id:") {
                done = true;
                format!("id: {id}")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

fn yaml_id(yaml: &str) -> String {
    yaml.lines()
        .find_map(|line| line.strip_prefix("id:"))
        .map(|rest| rest.trim().trim_matches(['"', '\'']).to_string())
        .unwrap_or_default()
}

/// Where an install goes: reuse the earlier copy's name, else a free one.
pub struct Placement {
    pub stem: String,
    pub id: String,
}

/// Pick a file stem and id that don't collide with anything on this machine.
pub fn place(
    wanted: &str,
    previous: Option<&Installed>,
    taken_ids: &BTreeSet<String>,
    taken_files: &BTreeSet<String>,
) -> Placement {
    if let Some(previous) = previous {
        let stem = Path::new(&previous.file)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&previous.local_id)
            .to_string();
        return Placement {
            stem,
            id: previous.local_id.clone(),
        };
    }
    let base = safe_stem(wanted);
    let mut n = 1;
    loop {
        let candidate = match n {
            1 => base.clone(),
            2 => format!("{base}-community"),
            _ => format!("{base}-community-{}", n - 1),
        };
        if !taken_ids.contains(&candidate) && !taken_files.contains(&candidate) {
            return Placement {
                stem: candidate.clone(),
                id: candidate,
            };
        }
        n += 1;
    }
}

/// Write a scenario package into the scenarios folder. Returns the YAML file name.
pub fn install_scenario(
    package: &Unpacked,
    placement: &Placement,
    dir: &Path,
) -> Result<String, String> {
    let main = package
        .manifest
        .get("main")
        .and_then(Value::as_str)
        .ok_or("The package names no scenario file.")?;
    let old_stem = Path::new(main)
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("The package names no scenario file.")?;
    let (_, yaml) = package
        .files
        .iter()
        .find(|(name, _)| name == main)
        .ok_or("The scenario file is missing from the package.")?;
    let yaml = String::from_utf8_lossy(yaml).into_owned();
    let file = format!("{}.yaml", placement.stem);
    let mut text = yaml.replace(&format!("{main}|"), &format!("{file}|"));
    if yaml_id(&text) != placement.id {
        text = set_yaml_id(&text, &placement.id);
    }
    for (name, data) in &package.files {
        if name == main {
            continue;
        }
        let Some((folder, rest)) = name.split_once('/') else {
            continue;
        };
        let Some(kind) = folder.strip_prefix(&format!("{old_stem}.")) else {
            continue;
        };
        if kind.is_empty() || !kind.chars().all(|c| c.is_ascii_alphanumeric()) {
            continue;
        }
        write_file(
            &dir.join(format!("{}.{kind}", placement.stem)).join(rest),
            data,
        )?;
    }
    write_file(&dir.join(&file), text.as_bytes())?;
    Ok(file)
}

/// Write a rule set package: its JSON beside the other rule sets and its
/// pictures on the shared library shelf, renamed so nothing is overwritten.
pub fn install_ruleset(
    package: &Unpacked,
    placement: &Placement,
    rulesets: &Path,
    art: &Path,
) -> Result<String, String> {
    let main = package
        .manifest
        .get("main")
        .and_then(Value::as_str)
        .ok_or("The package names no rule set file.")?;
    let (_, raw) = package
        .files
        .iter()
        .find(|(name, _)| name == main)
        .ok_or("The rule set file is missing from the package.")?;
    let mut text = String::from_utf8_lossy(raw).into_owned();
    let old_id = Path::new(main)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    for (name, data) in &package.files {
        let Some(picture) = name.strip_prefix(&format!("{old_id}.art/")) else {
            continue;
        };
        if picture.contains('/') || !IMAGES.contains(&ext(picture).as_str()) {
            continue;
        }
        let stored = format!("{}-{picture}", placement.id);
        write_file(&art.join(&stored), data)?;
        for (start, end, _, ref_name) in picture_refs(&text).into_iter().rev() {
            if ref_name == picture {
                text.replace_range(start..end, &format!("{}|{stored}", crate::assets::LIBRARY));
            }
        }
    }
    let mut value: Value = serde_json::from_str(&text)
        .map_err(|_| "The rule set file is not valid JSON.".to_string())?;
    if let Some(map) = value.as_object_mut() {
        map.insert("id".into(), json!(placement.id));
        map.remove("built_in");
    }
    let file = format!("{}.json", placement.id);
    write_file(
        &rulesets.join(&file),
        serde_json::to_string_pretty(&value)
            .unwrap_or_default()
            .as_bytes(),
    )?;
    Ok(file)
}

// ---- Requests -------------------------------------------------------------------

fn shop_post(session: &Session, route: &str, body: &Value, slow: bool) -> Result<Value, String> {
    let token = platform::bearer(Some(session)).map_err(Fail::text)?;
    let agent = if slow {
        platform::slow_agent()
    } else {
        platform::agent()
    };
    let reply = platform::send(
        agent
            .post(&format!("{}{route}", platform::shop_url()))
            .set("Authorization", &format!("Bearer {token}")),
        Some(body),
    )
    .map_err(Fail::text)?;
    if !reply.ok() {
        return Err(reply.refusal("The store refused that").text());
    }
    serde_json::from_str(&reply.body).map_err(|_| "The store's reply was unreadable.".to_string())
}

fn fetch_bytes(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let response = match platform::slow_agent().get(url).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(code, _)) => return Err(format!("The download failed ({code}).")),
        Err(ureq::Error::Transport(_)) => return Err(Fail::Offline.text()),
    };
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "The download was interrupted.".to_string())?;
    if bytes.len() > limit {
        return Err("The download is larger than the store allows.".into());
    }
    Ok(bytes)
}

struct Loaded {
    listings: Vec<Listing>,
    mine: Vec<Submission>,
    queue: Option<Vec<Submission>>,
    reports: Option<Vec<Report>>,
}

fn load(session: &Session, admin: bool) -> Result<Loaded, String> {
    let token = platform::bearer(Some(session)).map_err(Fail::text)?;
    let listings = platform::rows(
        &token,
        "shop_listings?select=*&order=approved_at.desc&limit=200",
    )
    .map_err(Fail::text)?;
    if !enedi_platform::accounts::may_list_own_submissions(&session.user_id, &session.user_id) {
        return Err("Sign in to read your submissions.".into());
    }
    let mine = platform::rows(
        &token,
        &format!(
            "shop_submissions?select=*&owner_id=eq.{}&order=created_at.desc&limit=200",
            platform::encode(&session.user_id)
        ),
    )
    .map_err(Fail::text)?;
    let admin =
        admin && enedi_platform::accounts::may_read_review_queue(&session.role, session.banned);
    let (queue, reports) = if admin {
        (
            Some(platform::rows(&token, "shop_submissions?select=*&status=neq.draft&order=submitted_at.desc.nullslast&limit=300").map_err(Fail::text)?),
            Some(platform::rows(&token, "shop_reports?select=*&order=created_at.desc&limit=300").map_err(Fail::text)?),
        )
    } else {
        (None, None)
    };
    Ok(Loaded {
        listings,
        mine,
        queue,
        reports,
    })
}

/// Download covers that aren't cached yet.
fn fetch_covers(session: &Session, ids: Vec<String>) {
    let missing: Vec<String> = ids
        .into_iter()
        .filter(|id| cover_path(id).is_some_and(|path| !path.is_file()))
        .collect();
    if missing.is_empty() {
        return;
    }
    let Ok(reply) = shop_post(session, "/covers", &json!({ "ids": missing }), false) else {
        return;
    };
    let Some(urls) = reply.get("covers").and_then(Value::as_object) else {
        return;
    };
    for (id, url) in urls {
        let (Some(path), Some(url)) = (cover_path(id), url.as_str()) else {
            continue;
        };
        if let Ok(bytes) = fetch_bytes(url, 8 * 1024 * 1024) {
            let tmp = path.with_extension("part");
            if write_file(&tmp, &bytes).is_ok() {
                let _ = std::fs::rename(tmp, &path);
            }
        }
    }
}

fn submit(session: &Session, draft: Value, package: Package) -> Result<String, String> {
    let mut body = draft;
    body["package"] = json!({ "bytes": package.bytes.len(), "sha256": package.sha256 });
    let started = shop_post(session, "/submit/start", &body, false)?;
    let id = started
        .get("id")
        .and_then(Value::as_str)
        .ok_or("The store did not open a submission.")?
        .to_string();
    let url = started
        .get("upload_url")
        .and_then(Value::as_str)
        .ok_or("The store gave no upload link.")?;
    match platform::slow_agent()
        .put(url)
        .set("Content-Type", "application/zip")
        .send_bytes(&package.bytes)
    {
        Ok(_) => {}
        Err(ureq::Error::Status(code, _)) => {
            return Err(format!("The upload was refused ({code})."));
        }
        Err(ureq::Error::Transport(_)) => return Err(Fail::Offline.text()),
    }
    shop_post(session, "/submit/finish", &json!({ "id": id }), true)?;
    Ok(id)
}

struct Download {
    bytes: Vec<u8>,
    version: i64,
}

fn download(session: &Session, id: &str) -> Result<Download, String> {
    let info = shop_post(session, "/download", &json!({ "id": id }), false)?;
    let url = info
        .get("url")
        .and_then(Value::as_str)
        .ok_or("The store gave no download link.")?;
    let bytes = fetch_bytes(url, MAX_PACKAGE)?;
    let expected = info
        .get("sha256")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if sha256_hex(&bytes) != expected {
        return Err("The download didn't match its checksum. Try again.".into());
    }
    Ok(Download {
        bytes,
        version: info.get("version").and_then(Value::as_i64).unwrap_or(1),
    })
}

fn review_detail(session: &Session, id: &str) -> Result<(Option<Checks>, Vec<Event>), String> {
    let token = platform::bearer(Some(session)).map_err(Fail::text)?;
    let id = platform::encode(id);
    let checks: Vec<Checks> = platform::rows(
        &token,
        &format!("shop_checks?select=*&submission_id=eq.{id}"),
    )
    .map_err(Fail::text)?;
    let events: Vec<Event> = platform::rows(
        &token,
        &format!("shop_events?select=*&submission_id=eq.{id}&order=at.asc"),
    )
    .map_err(Fail::text)?;
    Ok((checks.into_iter().next(), events))
}

// ---- Studio ---------------------------------------------------------------------

impl Studio {
    /// Read listings, your submissions and (for admins) the review queue.
    pub fn refresh_store(&mut self, force: bool) {
        let p = &mut self.platform;
        let Some(session) = p.session.clone() else {
            return;
        };
        let store = &mut p.store;
        if store.loading || (!force && store.fetched.is_some_and(|at| at.elapsed() < FRESH)) {
            return;
        }
        store.loading = true;
        let admin = session.is_admin_role()
            && enedi_platform::accounts::may_read_review_queue(&session.role, session.banned);
        p.run(move || {
            let result = load(&session, admin);
            if let Ok(loaded) = &result {
                let mut ids: Vec<String> = loaded
                    .listings
                    .iter()
                    .filter(|row| row.has_cover)
                    .map(|row| row.id.clone())
                    .collect();
                ids.extend(
                    loaded
                        .mine
                        .iter()
                        .filter(|row| !row.cover_key.is_empty())
                        .map(|row| row.id.clone()),
                );
                if let Some(queue) = &loaded.queue {
                    ids.extend(
                        queue
                            .iter()
                            .filter(|row| !row.cover_key.is_empty())
                            .map(|row| row.id.clone()),
                    );
                }
                ids.sort();
                ids.dedup();
                fetch_covers(&session, ids);
            }
            Box::new(move |s: &mut Studio| {
                let store = &mut s.platform.store;
                store.loading = false;
                store.fetched = Some(Instant::now());
                match result {
                    Ok(loaded) => {
                        store.listings = loaded.listings;
                        store.mine = loaded.mine;
                        if let Some(queue) = loaded.queue {
                            store.queue = queue;
                        }
                        if let Some(reports) = loaded.reports {
                            store.reports = reports;
                        }
                        store.note.clear();
                    }
                    Err(err) => store.note = err,
                }
            }) as Apply
        });
    }

    // -- Selling --

    pub fn open_submit_scenario(&mut self, id: &str) {
        let Some(scene) = self.scenarios.iter().find(|scene| scene.id == id).cloned() else {
            return;
        };
        if scene.built_in {
            self.show_flash("Catalog scenarios can't be sold. Make a copy and make it your own.");
            return;
        }
        self.open_submit(
            "scenario",
            &scene.id,
            &scene.title,
            &crate::platform::first_paragraph(&scene.description),
            &scene.credit,
        );
    }

    pub fn open_submit_ruleset(&mut self, id: &str) {
        let Some(book) = self.books.iter().find(|book| book.id == id).cloned() else {
            return;
        };
        if book.built_in {
            self.show_flash("Catalog rule sets can't be sold. Make a copy and make it your own.");
            return;
        }
        self.open_submit(
            "ruleset",
            &book.id,
            &book.name,
            book.says.trim(),
            &book.credit,
        );
    }

    pub(crate) fn open_submit(
        &mut self,
        kind: &str,
        item_id: &str,
        title: &str,
        summary: &str,
        credit: &Credits,
    ) {
        let me = self.account.name.trim().to_string();
        let credits = if credit.is_empty() {
            Credits::owned_by(&me)
        } else {
            credit.clone()
        };
        let previous = self
            .platform
            .store
            .latest_mine(kind, item_id)
            .map(|row| row.declarations.clone());
        let declared = |key: &str| {
            previous
                .as_ref()
                .and_then(|d| d.get(key))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let ai_use = AI_USES
            .iter()
            .position(|(id, _)| *id == declared("ai_use"))
            .unwrap_or(0);
        self.platform.store.submit = Some(SubmitDraft {
            kind: kind.into(),
            item_id: item_id.into(),
            title: TextEdit::new(title),
            summary: TextEdit::new(summary),
            designer: TextEdit::new(&credits.designer),
            author: TextEdit::new(&credits.author),
            publisher: TextEdit::new(&credits.publisher),
            developer: TextEdit::new(&credits.developer),
            owns_rights: false,
            ai_use,
            ai_details: TextEdit::new(&declared("ai_details")),
            sources: TextEdit::new(&declared("sources")),
            credits_sources: false,
            accepts_terms: false,
            stage: String::new(),
            error: String::new(),
            sending: false,
        });
        self.refresh_store(false);
    }

    pub fn close_submit(&mut self) {
        if self
            .platform
            .store
            .submit
            .as_ref()
            .is_some_and(|draft| draft.sending)
        {
            return;
        }
        self.platform.store.submit = None;
    }

    pub fn send_submission(&mut self) {
        let Some(session) = self.platform.session.clone() else {
            self.show_flash("Sign in to submit to the store.");
            return;
        };
        let Some(draft) = self.platform.store.submit.as_ref() else {
            return;
        };
        if draft.sending {
            return;
        }
        let declarations = match draft.declarations() {
            Ok(value) => value,
            Err(err) => {
                if let Some(draft) = self.platform.store.submit.as_mut() {
                    draft.error = err;
                }
                return;
            }
        };
        let (kind, item_id) = (draft.kind.clone(), draft.item_id.clone());
        let dirty_here = self.dirty
            && match kind.as_str() {
                "scenario" => self.scenario.as_deref() == Some(item_id.as_str()),
                _ => self.book.as_deref() == Some(item_id.as_str()),
            };
        let packaged = if dirty_here {
            Err("Save your changes first, then submit.".to_string())
        } else if kind == "scenario" {
            self.scenarios
                .iter()
                .find(|scene| scene.id == item_id)
                .ok_or("Scenario not found.".to_string())
                .and_then(package_scenario)
        } else {
            self.books
                .iter()
                .find(|book| book.id == item_id)
                .ok_or("Rule set not found.".to_string())
                .and_then(package_ruleset)
        };
        let Some(draft) = self.platform.store.submit.as_mut() else {
            return;
        };
        let package = match packaged {
            Ok(package) => package,
            Err(err) => {
                draft.error = err;
                return;
            }
        };
        let body = json!({
            "kind": kind,
            "item_id": item_id,
            "title": draft.title.text.trim(),
            "summary": draft.summary.text.trim(),
            "credits": draft.credits(),
            "declarations": declarations,
        });
        draft.error.clear();
        draft.sending = true;
        draft.stage = if package.skipped.is_empty() {
            format!(
                "Uploading {} files and running the store checks…",
                package.files
            )
        } else {
            format!(
                "Uploading {} files (left out {}: not allowed in the store)…",
                package.files,
                package.skipped.join(", ")
            )
        };
        self.platform.run(move || {
            let result = submit(&session, body, package);
            Box::new(move |s: &mut Studio| {
                if let Some(draft) = s.platform.store.submit.as_mut() {
                    draft.sending = false;
                    draft.stage.clear();
                }
                match result {
                    Ok(_) => {
                        s.platform.store.submit = None;
                        s.show_flash("Submitted for review. We'll show the result here.");
                        s.refresh_store(true);
                    }
                    Err(err) => {
                        if let Some(draft) = s.platform.store.submit.as_mut() {
                            draft.error = err;
                        }
                    }
                }
            }) as Apply
        });
    }

    pub fn withdraw_submission(&mut self, id: &str) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let id = id.to_string();
        self.platform.store.working = true;
        self.platform.run(move || {
            let result = shop_post(&session, "/submit/withdraw", &json!({ "id": id }), false);
            Box::new(move |s: &mut Studio| {
                s.platform.store.working = false;
                match result {
                    Ok(_) => {
                        s.platform.store.submit = None;
                        s.show_flash("Withdrawn from the store.");
                        s.refresh_store(true);
                    }
                    Err(err) => s.show_flash(err),
                }
            }) as Apply
        });
    }

    // -- Buying --

    pub fn pick_community(&mut self, id: &str) {
        self.shop_pick = None;
        self.platform.store.pick = Some(id.to_string());
    }

    /// Add an approved community item (or try one under review, for admins).
    pub fn install_community(&mut self, submission_id: &str) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let store = &self.platform.store;
        let (kind, item_id, title, listing_key) =
            if let Some(listing) = store.listing(submission_id) {
                (
                    listing.kind.clone(),
                    listing.item_id.clone(),
                    listing.title.clone(),
                    listing.listing_key.clone(),
                )
            } else if let Some(row) = store.queue.iter().find(|row| row.id == submission_id) {
                (
                    row.kind.clone(),
                    row.item_id.clone(),
                    row.title.clone(),
                    format!("review:{}", row.id),
                )
            } else {
                return;
            };
        if store.working {
            return;
        }
        let previous = store
            .installed
            .iter()
            .find(|row| row.listing_key == listing_key)
            .cloned();
        let taken_ids: BTreeSet<String> = match kind.as_str() {
            "scenario" => self
                .scenarios
                .iter()
                .map(|scene| scene.id.clone())
                .collect(),
            _ => self.books.iter().map(|book| book.id.clone()).collect(),
        };
        let mut taken_files: BTreeSet<String> = BTreeSet::new();
        let folder = if kind == "scenario" {
            crate::hold::scenarios_dir()
        } else {
            crate::hold::rulesets_dir()
        };
        if let Ok(entries) = std::fs::read_dir(&folder) {
            for entry in entries.flatten() {
                if let Some(stem) = entry.path().file_stem().and_then(|s| s.to_str()) {
                    taken_files.insert(stem.to_string());
                }
            }
        }
        let placement = place(&item_id, previous.as_ref(), &taken_ids, &taken_files);
        let available = available_packages(&self.books, &store.installed);
        let id = submission_id.to_string();
        self.platform.store.working = true;
        self.show_flash(format!("Adding {title}…"));
        self.platform.run(move || {
            let result = download(&session, &id).and_then(|got| {
                let art = crate::audio::beside_kind(crate::assets::LIBRARY, "art")
                    .ok_or("No library art shelf.")?;
                let sha = sha256_hex(&got.bytes);
                let row = apply_library_install(
                    &got.bytes,
                    &sha,
                    got.version,
                    &listing_key,
                    &id,
                    &title,
                    previous.as_ref(),
                    &available,
                    &placement,
                    &package_shelf(),
                    &crate::hold::scenarios_dir(),
                    &crate::hold::rulesets_dir(),
                    &art,
                )?;
                let scene = (row.kind == "scenario")
                    .then(|| {
                        crate::catalog::read_scenario(&crate::hold::scenarios_dir().join(&row.file))
                    })
                    .flatten();
                let book = (row.kind == "ruleset")
                    .then(|| {
                        crate::catalog::rules()
                            .1
                            .into_iter()
                            .find(|book| book.id == placement.id)
                    })
                    .flatten();
                if scene.is_none() && book.is_none() {
                    if let Some(previous) = previous.as_ref() {
                        let _ = restore_snapshot(
                            &package_shelf(),
                            previous,
                            &crate::hold::scenarios_dir(),
                            &crate::hold::rulesets_dir(),
                            &art,
                        );
                    }
                    return Err("It downloaded, but Studio couldn't open it. Report it so the seller can fix it.".into());
                }
                Ok((row, scene, book))
            });
            Box::new(move |s: &mut Studio| {
                s.platform.store.working = false;
                match result {
                    Ok((row, scene, book)) => {
                        if let Some(scene) = scene {
                            match s.scenarios.iter_mut().find(|item| item.id == scene.id) {
                                Some(item) => *item = scene,
                                None => s.scenarios.push(scene),
                            }
                        }
                        if let Some(book) = book {
                            match s.books.iter_mut().find(|item| item.id == book.id) {
                                Some(item) => *item = book,
                                None => s.books.push(book),
                            }
                        }
                        let store = &mut s.platform.store;
                        store.installed.retain(|item| item.listing_key != listing_key);
                        store.installed.push(row);
                        save_installed(&store.installed);
                        s.show_flash(format!("{title} is in your library."));
                    }
                    Err(err) => s.show_flash(err),
                }
            }) as Apply
        });
    }

    /// Restore the previous library copy of an installed community item.
    pub fn rollback_community(&mut self, listing_key: &str) {
        let Some(current) = self
            .platform
            .store
            .installed
            .iter()
            .find(|row| row.listing_key == listing_key)
            .cloned()
        else {
            self.show_flash("Nothing from this listing is installed.");
            return;
        };
        let art = match crate::audio::beside_kind(crate::assets::LIBRARY, "art") {
            Some(path) => path,
            None => {
                self.show_flash("No library art shelf.");
                return;
            }
        };
        match rollback_library_install(
            &current,
            &package_shelf(),
            &crate::hold::scenarios_dir(),
            &crate::hold::rulesets_dir(),
            &art,
        ) {
            Ok(previous) => {
                let store = &mut self.platform.store;
                store.installed.retain(|row| row.listing_key != listing_key);
                store.installed.push(previous);
                save_installed(&store.installed);
                self.show_flash("Restored the earlier copy.");
            }
            Err(err) => self.show_flash(err),
        }
    }

    pub fn pin_open_campaign(&mut self) {
        let Some(id) = self.table.scenario.clone() else {
            return;
        };
        let Some(scene) = self.scenarios.iter().find(|scene| scene.id == id).cloned() else {
            return;
        };
        if let Err(err) = pin_started_campaign(&scene, &self.platform.store.installed) {
            self.show_flash(err);
        }
    }

    pub fn upgrade_open_campaign(&mut self) {
        let Some(id) = self.table.scenario.clone() else {
            return;
        };
        let Some(scene) = self.scenarios.iter().find(|scene| scene.id == id).cloned() else {
            return;
        };
        match upgrade_started_campaign(&scene, &self.platform.store.installed, &self.books) {
            Ok(pin) => self.show_flash(format!(
                "This campaign now uses scenario version {}.",
                pin.scenario.version
            )),
            Err(err) => self.show_flash(err),
        }
    }

    pub fn rollback_open_campaign(&mut self) {
        let Some(id) = self.table.scenario.clone() else {
            return;
        };
        let Some(scene) = self.scenarios.iter().find(|scene| scene.id == id).cloned() else {
            return;
        };
        match rollback_started_campaign(&scene) {
            Ok(pin) => self.show_flash(format!(
                "This campaign is back on scenario version {}.",
                pin.scenario.version
            )),
            Err(err) => self.show_flash(err),
        }
    }

    /// Open what an installed community item became on this machine.
    pub fn open_installed(&mut self, listing_key: &str) {
        let Some(row) = self
            .platform
            .store
            .installed
            .iter()
            .find(|row| row.listing_key == listing_key)
            .cloned()
        else {
            return;
        };
        if row.kind == "scenario" {
            self.pick_table_scenario(&row.local_id);
            self.show_play();
        } else {
            self.show_my_rules();
            self.open_rules_book(&row.local_id);
        }
    }

    // -- Reports --

    pub fn open_report(&mut self, submission_id: &str) {
        let Some(listing) = self.platform.store.listing(submission_id) else {
            return;
        };
        self.platform.store.report = Some(ReportDraft {
            submission_id: listing.id.clone(),
            title: listing.title.clone(),
            reason: None,
            details: TextEdit::new(""),
            error: String::new(),
            sending: false,
        });
    }

    pub fn close_report(&mut self) {
        self.platform.store.report = None;
    }

    pub fn send_report(&mut self) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let Some(draft) = self.platform.store.report.as_mut() else {
            return;
        };
        if draft.sending {
            return;
        }
        let Some(reason) = draft
            .reason
            .and_then(|at| REASONS.get(at))
            .map(|(id, _)| *id)
        else {
            draft.error = "Choose what's wrong.".into();
            return;
        };
        let details = draft.details.text.trim().to_string();
        if reason == "other" && details.chars().count() < 10 {
            draft.error = "Tell us what's wrong.".into();
            return;
        }
        draft.error.clear();
        draft.sending = true;
        let body =
            json!({ "submission_id": draft.submission_id, "reason": reason, "details": details });
        self.platform.run(move || {
            let result = platform::bearer(Some(&session))
                .map_err(Fail::text)
                .and_then(|token| {
                    let reply = platform::rest("POST", "shop_reports", &token, Some(&body))
                        .map_err(Fail::text)?;
                    if reply.ok() {
                        Ok(())
                    } else if reply.code() == "23505" {
                        Err("You've already reported this. An admin will look at it.".into())
                    } else {
                        Err(reply.refusal("Enedi could not send the report").text())
                    }
                });
            Box::new(move |s: &mut Studio| match result {
                Ok(()) => {
                    s.platform.store.report = None;
                    s.show_flash("Thanks. An admin will review your report.");
                }
                Err(err) => {
                    if let Some(draft) = s.platform.store.report.as_mut() {
                        draft.sending = false;
                        draft.error = err;
                    }
                }
            }) as Apply
        });
    }

    // -- Review (admins) --

    pub fn show_review(&mut self) {
        if !self.platform.admin {
            self.show_news();
            return;
        }
        self.enter_surface(Surface::Review);
        self.refresh_store(true);
    }

    pub fn set_review_tab(&mut self, tab: ReviewTab) {
        let store = &mut self.platform.store;
        store.review_tab = tab;
        store.review_pick = None;
        store.checks = None;
        store.events.clear();
        store.confirm = None;
    }

    pub fn pick_review(&mut self, id: &str) {
        let store = &mut self.platform.store;
        store.review_pick = Some(id.to_string());
        store.checks = None;
        store.events.clear();
        store.confirm = None;
        store.review_message.clear();
        store.review_note = TextEdit::new("");
        if let Some(row) = store.queue.iter().find(|row| row.id == id) {
            if store.review_tab == ReviewTab::Reports || !store.review_tab.holds(&row.status) {
                store.review_tab = ReviewTab::ALL
                    .into_iter()
                    .find(|tab| tab.holds(&row.status))
                    .unwrap_or(store.review_tab);
            }
        }
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let id = id.to_string();
        self.platform.run(move || {
            let result = review_detail(&session, &id);
            Box::new(move |s: &mut Studio| {
                let store = &mut s.platform.store;
                if store.review_pick.as_deref() != Some(id.as_str()) {
                    return;
                }
                match result {
                    Ok((checks, events)) => {
                        store.checks = checks;
                        store.events = events;
                    }
                    Err(err) => store.review_message = err,
                }
            }) as Apply
        });
    }

    /// Approve, request changes, reject or remove the open submission.
    pub fn review_action(&mut self, action: &str) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let store = &mut self.platform.store;
        let Some(id) = store.review_pick.clone() else {
            return;
        };
        if store.working {
            return;
        }
        let note = store.review_note.text.trim().to_string();
        if action != "approve" && note.chars().count() < 5 {
            store.review_message =
                "Write a note for the seller first. They see it with the result.".into();
            return;
        }
        if matches!(action, "reject" | "remove") && store.confirm.as_deref() != Some(action) {
            store.confirm = Some(action.to_string());
            return;
        }
        store.working = true;
        store.confirm = None;
        store.review_message = "Saving…".into();
        let action = action.to_string();
        self.platform.run(move || {
            let result = shop_post(
                &session,
                "/admin/review",
                &json!({ "id": id, "action": action, "note": note }),
                false,
            );
            Box::new(move |s: &mut Studio| {
                let store = &mut s.platform.store;
                store.working = false;
                match result {
                    Ok(reply) => {
                        let status = reply
                            .get("status")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        store.review_message.clear();
                        store.review_note = TextEdit::new("");
                        if let Some(row) = store.queue.iter_mut().find(|row| row.id == id) {
                            row.status = status.clone();
                        }
                        s.show_flash(format!("Marked {}.", status_label(&status).to_lowercase()));
                        s.refresh_store(true);
                        s.pick_review(&id);
                    }
                    Err(err) => store.review_message = err,
                }
            }) as Apply
        });
    }

    pub fn cancel_review_confirm(&mut self) {
        self.platform.store.confirm = None;
    }

    pub fn recheck_submission(&mut self) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let store = &mut self.platform.store;
        let Some(id) = store.review_pick.clone() else {
            return;
        };
        if store.working {
            return;
        }
        store.working = true;
        store.review_message = "Running the checks again…".into();
        self.platform.run(move || {
            let result = shop_post(&session, "/admin/recheck", &json!({ "id": id }), true);
            Box::new(move |s: &mut Studio| {
                s.platform.store.working = false;
                match result {
                    Ok(_) => {
                        s.platform.store.review_message = "Checks updated.".into();
                        s.refresh_store(true);
                        s.pick_review(&id);
                    }
                    Err(err) => s.platform.store.review_message = err,
                }
            }) as Apply
        });
    }

    /// Hand the package's signed link to the browser for a manual look.
    pub fn download_submission(&mut self) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let Some(id) = self.platform.store.review_pick.clone() else {
            return;
        };
        self.platform.run(move || {
            let result = shop_post(&session, "/download", &json!({ "id": id }), false);
            Box::new(move |s: &mut Studio| match result {
                Ok(reply) => match reply.get("url").and_then(Value::as_str) {
                    Some(url) => s.open_news_link(url),
                    None => s.show_flash("The store gave no download link."),
                },
                Err(err) => s.show_flash(err),
            }) as Apply
        });
    }

    /// Close a report: `resolved` (acted on) or `dismissed` (nothing wrong).
    pub fn resolve_report(&mut self, report_id: &str, status: &str) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let note = self.platform.store.review_note.text.trim().to_string();
        let body = json!({
            "status": status,
            "resolution": note,
            "resolved_by": session.user_id,
            "resolved_at": platform::iso_now(),
        });
        let path = format!("shop_reports?id=eq.{}", platform::encode(report_id));
        self.platform.store.working = true;
        self.platform.run(move || {
            let result = platform::bearer(Some(&session))
                .map_err(Fail::text)
                .and_then(|token| {
                    let reply =
                        platform::rest("PATCH", &path, &token, Some(&body)).map_err(Fail::text)?;
                    if reply.ok() {
                        Ok(())
                    } else {
                        Err(reply.refusal("Enedi could not update the report").text())
                    }
                });
            Box::new(move |s: &mut Studio| {
                s.platform.store.working = false;
                match result {
                    Ok(()) => {
                        s.show_flash("Report closed.");
                        s.refresh_store(true);
                    }
                    Err(err) => s.show_flash(err),
                }
            }) as Apply
        });
    }

    /// Deliver store data as if it had just loaded (tests and snapshot scenes).
    pub fn seed_store(
        &mut self,
        listings: Vec<Listing>,
        mine: Vec<Submission>,
        queue: Vec<Submission>,
        reports: Vec<Report>,
    ) {
        let store = &mut self.platform.store;
        store.listings = listings;
        store.mine = mine;
        store.queue = queue;
        store.reports = reports;
        store.loading = false;
        store.fetched = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("enedi-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut packer = Packer::new();
        let mut manifest = json!({});
        for (name, bytes) in files {
            if *name == "enedi.json" {
                manifest = serde_json::from_slice(bytes).unwrap();
            } else {
                packer.add(name.to_string(), bytes.to_vec());
            }
        }
        packer.finish(manifest).unwrap().bytes
    }

    #[test]
    fn picture_references_are_found_in_yaml_and_json() {
        let text = "art: scene.yaml|cover.png\nicon: \"library.yaml|wolf.jpg\"\nnote: a|b and x.yaml|notes.txt";
        let refs = picture_refs(text);
        let names: Vec<_> = refs
            .iter()
            .map(|(_, _, owner, name)| format!("{owner}|{name}"))
            .collect();
        assert_eq!(names, vec!["scene.yaml|cover.png", "library.yaml|wolf.jpg"]);
        let (start, end, ..) = &refs[1];
        assert_eq!(&text[*start..*end], "library.yaml|wolf.jpg");
    }

    #[test]
    fn installs_never_overwrite_and_updates_reuse_their_place() {
        let ids: BTreeSet<String> = ["fog-chapel".to_string()].into();
        let files: BTreeSet<String> = ["fog-chapel-community".to_string()].into();
        let fresh = place("Fog Chapel!", None, &ids, &files);
        assert_eq!(fresh.id, "fog-chapel-community-2");
        let previous = Installed {
            local_id: "fog-chapel-x".into(),
            file: "fog-chapel-x.yaml".into(),
            ..Installed::default()
        };
        let again = place("fog-chapel", Some(&previous), &ids, &files);
        assert_eq!(
            (again.stem.as_str(), again.id.as_str()),
            ("fog-chapel-x", "fog-chapel-x")
        );
        assert_eq!(safe_stem("../../etc"), "etc");
    }

    #[test]
    fn scenario_packages_install_under_a_new_name() {
        let dir = temp("scenario");
        let manifest = br#"{"kind":"scenario","item_id":"fog","main":"fog.yaml"}"#;
        let yaml = b"id: fog\ntitle: Fog\nart: fog.yaml|cover.png\n";
        let bytes = zip_of(&[
            ("enedi.json", manifest),
            ("fog.yaml", yaml),
            ("fog.art/cover.png", b"png"),
            ("other/x.png", b"no"),
        ]);
        let package = unpack(&bytes).unwrap();
        let file = install_scenario(
            &package,
            &Placement {
                stem: "fog-community".into(),
                id: "fog-community".into(),
            },
            &dir,
        )
        .unwrap();
        assert_eq!(file, "fog-community.yaml");
        let text = std::fs::read_to_string(dir.join(&file)).unwrap();
        assert!(
            text.contains("id: fog-community")
                && text.contains("art: fog-community.yaml|cover.png"),
            "{text}"
        );
        assert!(dir.join("fog-community.art/cover.png").is_file());
        assert!(!dir.join("other").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn ruleset_packages_rename_their_id_and_pictures() {
        let dir = temp("ruleset");
        let art = dir.join("library.art");
        let manifest = br#"{"kind":"ruleset","item_id":"dicebound","main":"dicebound.json"}"#;
        let json = br#"{"id":"dicebound","built_in":true,"art":"library.yaml|cover.png"}"#;
        let bytes = zip_of(&[
            ("enedi.json", manifest),
            ("dicebound.json", json),
            ("dicebound.art/cover.png", b"png"),
        ]);
        let package = unpack(&bytes).unwrap();
        let placement = Placement {
            stem: "dicebound-community".into(),
            id: "dicebound-community".into(),
        };
        let file = install_ruleset(&package, &placement, &dir, &art).unwrap();
        let value: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(file)).unwrap()).unwrap();
        assert_eq!(value["id"], "dicebound-community");
        assert!(
            value.get("built_in").is_none(),
            "an install never claims to be catalog content"
        );
        assert_eq!(value["art"], "library.yaml|dicebound-community-cover.png");
        assert!(art.join("dicebound-community-cover.png").is_file());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unsafe_packages_are_refused() {
        assert!(unpack(b"not a zip").is_err());
        let manifest: &[u8] = br#"{"main":"a.yaml"}"#;
        let evil = zip_of(&[("enedi.json", manifest), ("../escape.yaml", b"x")]);
        assert!(unpack(&evil).unwrap_err().contains("unsafe path"));
        let no_manifest = zip_of(&[("a.yaml", b"x")]);
        assert!(unpack(&no_manifest).is_err());
        let skipped = unpack(&zip_of(&[
            ("enedi.json", manifest),
            ("run.sh", b"rm"),
            ("a.yaml", b"x"),
        ]))
        .unwrap();
        assert_eq!(skipped.files.len(), 1);
    }

    #[test]
    fn declarations_are_required_before_anything_uploads() {
        let mut draft = SubmitDraft {
            kind: "scenario".into(),
            item_id: "fog".into(),
            title: TextEdit::new("Fog"),
            summary: TextEdit::new(""),
            designer: TextEdit::new(""),
            author: TextEdit::new("Mira"),
            publisher: TextEdit::new(""),
            developer: TextEdit::new(""),
            owns_rights: false,
            ai_use: 1,
            ai_details: TextEdit::new(""),
            sources: TextEdit::new(""),
            credits_sources: false,
            accepts_terms: false,
            stage: String::new(),
            error: String::new(),
            sending: false,
        };
        assert!(
            draft
                .declarations()
                .unwrap_err()
                .contains("hold the rights")
        );
        draft.owns_rights = true;
        assert!(draft.declarations().unwrap_err().contains("AI tools"));
        draft.ai_details = TextEdit::new("Cover painted over an AI sketch");
        draft.credits_sources = true;
        assert!(draft.declarations().unwrap_err().contains("content rules"));
        draft.accepts_terms = true;
        let value = draft.declarations().unwrap();
        assert_eq!(value["ai_use"], "assisted");
        draft.author = TextEdit::new("");
        assert!(draft.declarations().unwrap_err().contains("Credit"));
    }

    /// Full round trip against the live store. Needs a verified admin test account:
    /// DM_LIVE_EMAIL, DM_LIVE_PASSWORD_FILE, and DM_CONTENT pointing at scratch content.
    #[test]
    #[ignore]
    fn live_submit_review_and_install() {
        let email = std::env::var("DM_LIVE_EMAIL").expect("DM_LIVE_EMAIL");
        let password = std::fs::read_to_string(
            std::env::var("DM_LIVE_PASSWORD_FILE").expect("DM_LIVE_PASSWORD_FILE"),
        )
        .unwrap();
        assert!(
            std::env::var("DM_CONTENT").is_ok_and(|dir| dir.starts_with("/tmp/")),
            "run against scratch content only"
        );
        let session = platform::live_sign_in(&email, password.trim()).expect("sign in");
        assert!(
            session.is_admin_role() && !session.banned,
            "the test account reviews its own submission"
        );

        let dir = crate::hold::scenarios_dir();
        let library_art =
            crate::audio::beside_kind(crate::assets::LIBRARY, "art").expect("library art shelf");
        let picture = std::fs::read_dir(&library_art)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .find(|name| IMAGES.contains(&ext(name).as_str()))
            .expect("a library picture");
        let yaml = format!(
            "id: store-probe\ntitle: The Lamplighter's Debt\nruleset: ember-lite\nart: library.yaml|{picture}\n\
             description: |\n  A lamplighter owes a debt to the river spirits and the town must decide whether to pay it.\n  \
             The players walk the flooded lanes at dusk, bargaining with ferrymen and listening for the bell beneath the water.\n\
             starting_location: quay\nlocations:\n  - id: quay\n    name: The Low Quay\n    \
             description: Lanterns sway over black water while the ferrymen wait for payment.\n"
        );
        std::fs::write(dir.join("store-probe.yaml"), yaml).unwrap();
        let scene = crate::catalog::read_scenario(&dir.join("store-probe.yaml"))
            .expect("probe scenario reads");

        let package = package_scenario(&scene).expect("package");
        let unpacked = unpack(&package.bytes).unwrap();
        let names: Vec<&str> = unpacked
            .files
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert!(
            names.contains(&format!("store-probe.art/{picture}").as_str()),
            "borrowed art travels: {names:?}"
        );
        let main = String::from_utf8_lossy(
            &unpacked
                .files
                .iter()
                .find(|(name, _)| name == "store-probe.yaml")
                .unwrap()
                .1,
        )
        .into_owned();
        assert!(
            main.contains(&format!("store-probe.yaml|{picture}")),
            "{main}"
        );

        let body = json!({
            "kind": "scenario",
            "item_id": scene.id,
            "title": scene.title,
            "summary": "Live test submission.",
            "credits": { "designer": "Store Probe" },
            "declarations": {
                "owns_rights": true, "ai_use": "none", "ai_details": "", "sources": "",
                "credits_sources": true, "accepts_terms": true
            },
        });
        let id = submit(&session, body, package).expect("submit");
        let loaded = load(&session, true).expect("load");
        let mine = loaded
            .mine
            .iter()
            .find(|row| row.id == id)
            .expect("listed under mine");
        assert_eq!(mine.status, "pending");
        assert!(
            loaded
                .queue
                .as_ref()
                .unwrap()
                .iter()
                .any(|row| row.id == id),
            "admins see it in the queue"
        );
        let (checks, _) = review_detail(&session, &id).expect("checks");
        let checks = checks.expect("checks ran");
        assert!(
            !checks.flags.is_empty(),
            "at least the seller and AI notes are flagged"
        );
        eprintln!(
            "risk {} · flags {:?}",
            mine.risk,
            checks
                .flags
                .iter()
                .map(|f| f.code.as_str())
                .collect::<Vec<_>>()
        );

        shop_post(
            &session,
            "/admin/review",
            &json!({ "id": id, "action": "approve", "note": "" }),
            false,
        )
        .expect("approve");
        let loaded = load(&session, true).expect("load");
        let listing = loaded
            .listings
            .iter()
            .find(|row| row.id == id)
            .expect("approved work is listed");
        assert!(!listing.listing_key.is_empty());
        assert!(listing.has_cover, "the cover was stored");

        let got = download(&session, &id).expect("download");
        let package = unpack(&got.bytes).unwrap();
        let installs =
            std::env::temp_dir().join(format!("enedi-live-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&installs);
        let placement = Placement {
            stem: "store-probe-community".into(),
            id: "store-probe-community".into(),
        };
        let file = install_scenario(&package, &placement, &installs).expect("install");
        let installed =
            crate::catalog::read_scenario(&installs.join(&file)).expect("installed scenario reads");
        assert_eq!(installed.id, "store-probe-community");
        assert_eq!(installed.title, "The Lamplighter's Debt");
        assert!(
            installs
                .join(format!("store-probe-community.art/{picture}"))
                .is_file()
        );

        shop_post(
            &session,
            "/admin/review",
            &json!({ "id": id, "action": "remove", "note": "Live test cleanup." }),
            false,
        )
        .expect("remove");
        let loaded = load(&session, true).expect("load");
        assert!(
            !loaded.listings.iter().any(|row| row.id == id),
            "removed work leaves the Shop"
        );
        let _ = std::fs::remove_dir_all(&installs);
        let _ = std::fs::remove_file(dir.join("store-probe.yaml"));
    }

    #[test]
    fn rows_parse_from_the_data_api() {
        let listing: Vec<Listing> = serde_json::from_str(
            r#"[{"id":"a","kind":"scenario","item_id":"fog","title":"Fog","summary":"","credits":{"designer":"Mira"},
                "version":2,"owner_name":"Mira","package_bytes":10,"package_sha256":"x","has_cover":true,
                "approved_at":"2026-12-10T00:00:00+00:00","listing_key":"k"}]"#,
        )
        .unwrap();
        assert_eq!(listing[0].credits.designer, "Mira");
        let checks: Vec<Checks> = serde_json::from_str(
            r#"[{"submission_id":"a","flags":[{"level":"high","code":"copied_text","message":"m"}],
                "duplicates":[{"source":"catalog","key":"k","title":"Ember","same_files":["a.png"],"similar_images":[],"text_similarity":1}],
                "ai":{"error":"x"},"seller":{},"fingerprint":{"preview":"The lantern"},"ran_at":"2026"}]"#,
        )
        .unwrap();
        assert_eq!(checks[0].duplicates[0].text_similarity, 1.0);
        assert_eq!(checks[0].preview(), "The lantern");
        assert_eq!(status_label("changes_requested"), "Changes requested");
    }

    fn scenario_zip(version_note: &str, ruleset: &str) -> Vec<u8> {
        let manifest = format!(
            r#"{{"format":1,"kind":"scenario","item_id":"fog","main":"fog.yaml","ruleset":"{ruleset}","dependencies":[{{"kind":"ruleset","item_id":"{ruleset}"}}]}}"#
        );
        let yaml = format!("id: fog\ntitle: Fog {version_note}\nruleset: {ruleset}\n");
        zip_of(&[
            ("enedi.json", manifest.as_bytes()),
            ("fog.yaml", yaml.as_bytes()),
        ])
    }

    #[test]
    fn a_refused_install_leaves_the_previous_copy_unchanged() {
        let root = temp("pin-install");
        let scenarios = root.join("scenarios");
        let rulesets = root.join("rulesets");
        let art = root.join("art");
        std::fs::create_dir_all(&scenarios).unwrap();
        std::fs::create_dir_all(&rulesets).unwrap();
        std::fs::create_dir_all(&art).unwrap();
        let placement = Placement {
            stem: "fog-community".into(),
            id: "fog-community".into(),
        };
        let harbour = [enedi_core::packages::Available {
            kind: "ruleset".into(),
            item_id: "harbour".into(),
            version: 0,
            catalog: true,
        }];
        let first = scenario_zip("one", "harbour");
        let installed = apply_library_install(
            &first,
            &sha256_hex(&first),
            1,
            "scenario:fog",
            "sub-1",
            "Fog",
            None,
            &harbour,
            &placement,
            &root,
            &scenarios,
            &rulesets,
            &art,
        )
        .unwrap();
        let before = std::fs::read_to_string(scenarios.join("fog-community.yaml")).unwrap();
        assert!(before.contains("Fog one"), "{before}");

        let missing = scenario_zip("two", "missing-rules");
        let err = apply_library_install(
            &missing,
            &sha256_hex(&missing),
            2,
            "scenario:fog",
            "sub-2",
            "Fog",
            Some(&installed),
            &harbour,
            &placement,
            &root,
            &scenarios,
            &rulesets,
            &art,
        )
        .unwrap_err();
        assert!(err.contains("missing-rules"), "{err}");
        let after = std::fs::read_to_string(scenarios.join("fog-community.yaml")).unwrap();
        assert_eq!(after, before);

        let second = scenario_zip("two", "harbour");
        let updated = apply_library_install(
            &second,
            &sha256_hex(&second),
            2,
            "scenario:fog",
            "sub-2",
            "Fog",
            Some(&installed),
            &harbour,
            &placement,
            &root,
            &scenarios,
            &rulesets,
            &art,
        )
        .unwrap();
        let upgraded = std::fs::read_to_string(scenarios.join("fog-community.yaml")).unwrap();
        assert!(upgraded.contains("Fog two"), "{upgraded}");
        let restored =
            rollback_library_install(&updated, &root, &scenarios, &rulesets, &art).unwrap();
        assert_eq!(restored.version, 1);
        let rolled = std::fs::read_to_string(scenarios.join("fog-community.yaml")).unwrap();
        assert!(rolled.contains("Fog one"), "{rolled}");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_kept_scenario_copy_includes_its_sidecar_and_journal() {
        let root = temp("pin-companions");
        let scenarios = root.join("scenarios");
        std::fs::create_dir_all(&scenarios).unwrap();
        std::fs::write(
            scenarios.join("fog-community.yaml"),
            "id: fog\ntitle: Fog\nruleset: harbour\njournal_file: fog-journal.yaml\n",
        )
        .unwrap();
        std::fs::write(
            scenarios.join("fog-community.procedures.json"),
            "{\"procedures\":[]}",
        )
        .unwrap();
        std::fs::write(scenarios.join("fog-journal.yaml"), "entries: []\n").unwrap();
        let row = Installed {
            listing_key: "scenario:fog".into(),
            kind: "scenario".into(),
            item_id: "fog".into(),
            local_id: "fog".into(),
            file: "fog-community.yaml".into(),
            version: 1,
            ..Installed::default()
        };
        snapshot_install(
            &root,
            &row,
            &scenarios,
            &root.join("rulesets"),
            &root.join("art"),
        )
        .unwrap();
        let kept = versions_dir(&root, "scenario:fog", 1);
        assert!(kept.join("fog-community.procedures.json").is_file());
        assert!(kept.join("fog-journal.yaml").is_file());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn studio_packages_a_saved_scenario_and_ruleset_into_installable_zips() {
        let stamp = format!("pack53-{}", std::process::id());
        let content = temp("pack53-content");
        crate::hold::set_test_content_root(Some(content.clone()));
        let scenarios = crate::hold::scenarios_dir();
        let rulesets = crate::hold::rulesets_dir();
        std::fs::create_dir_all(&scenarios).unwrap();
        std::fs::create_dir_all(&rulesets).unwrap();
        let scenario_file = format!("{stamp}.yaml");
        let scenario_path = scenarios.join(&scenario_file);
        let art_dir = scenarios.join(format!("{stamp}.art"));
        std::fs::create_dir_all(&art_dir).unwrap();
        std::fs::write(art_dir.join("cover.png"), b"png").unwrap();
        std::fs::write(
            &scenario_path,
            format!(
                "id: {stamp}\ntitle: Pack Chapel\nruleset: harbour\nart: {scenario_file}|cover.png\n"
            ),
        )
        .unwrap();
        let ruleset_path = rulesets.join(format!("{stamp}.json"));
        let ruleset_cover = format!("{stamp}-cover.png");
        std::fs::write(
            &ruleset_path,
            format!(
                r#"{{"id":"{stamp}","name":"Harbour Pack","art":"library.yaml|{ruleset_cover}"}}"#
            ),
        )
        .unwrap();
        let library_art = crate::audio::beside_kind(crate::assets::LIBRARY, "art");
        if let Some(dir) = &library_art {
            let _ = std::fs::create_dir_all(dir);
            let _ = std::fs::write(dir.join(&ruleset_cover), b"png");
        }

        let scene = crate::model::Scenario {
            id: stamp.clone(),
            title: "Pack Chapel".into(),
            ruleset: "harbour".into(),
            file: scenario_file.clone(),
            source_yaml: String::new(),
            description: String::new(),
            setup: String::new(),
            voice: String::new(),
            credit: crate::model::Credits {
                designer: String::new(),
                author: String::new(),
                publisher: String::new(),
                developer: String::new(),
            },
            built_in: false,
            art: format!("{scenario_file}|cover.png"),
            starting: String::new(),
            ending: String::new(),
            places: Vec::new(),
            people: Vec::new(),
            items: Vec::new(),
            facts: Vec::new(),
            aims: Vec::new(),
            threats: Vec::new(),
            sheets: Vec::new(),
        };
        let book: crate::model::Book = serde_json::from_value(json!({
            "id": stamp,
            "name": "Harbour Pack",
            "family": "",
            "says": "",
            "runs": false,
            "chapters": [],
            "art": format!("library.yaml|{ruleset_cover}"),
        }))
        .expect("ruleset");

        let scenario_package = package_scenario(&scene).expect("scenario zip");
        let ruleset_package = package_ruleset(&book).expect("ruleset zip");
        let scenario_unpacked = unpack(&scenario_package.bytes).expect("scenario unpack");
        let ruleset_unpacked = unpack(&ruleset_package.bytes).expect("ruleset unpack");
        let scenario_manifest = enedi_core::packages::parse_manifest(&scenario_unpacked.manifest)
            .expect("scenario manifest");
        let ruleset_manifest = enedi_core::packages::parse_manifest(&ruleset_unpacked.manifest)
            .expect("ruleset manifest");
        assert_eq!(scenario_manifest.kind, "scenario");
        assert_eq!(ruleset_manifest.kind, "ruleset");
        assert!(
            scenario_manifest
                .dependencies
                .iter()
                .any(|dep| dep.kind == "ruleset" && dep.item_id == "harbour")
        );
        enedi_core::packages::check_compatibility(&scenario_manifest).expect("scenario format");
        enedi_core::packages::check_compatibility(&ruleset_manifest).expect("ruleset format");
        enedi_core::packages::check_dependencies(
            &scenario_manifest,
            &[enedi_core::packages::Available {
                kind: "ruleset".into(),
                item_id: "harbour".into(),
                version: 0,
                catalog: true,
            }],
        )
        .expect("scenario depends on harbour");

        let install_root = temp("pack53-install");
        let install_scenarios = install_root.join("scenarios");
        let install_rulesets = install_root.join("rulesets");
        let install_art = install_root.join("art");
        std::fs::create_dir_all(&install_scenarios).unwrap();
        std::fs::create_dir_all(&install_rulesets).unwrap();
        std::fs::create_dir_all(&install_art).unwrap();
        let harbour = [enedi_core::packages::Available {
            kind: "ruleset".into(),
            item_id: "harbour".into(),
            version: 0,
            catalog: true,
        }];
        let installed_scenario = apply_library_install(
            &scenario_package.bytes,
            &scenario_package.sha256,
            1,
            &format!("scenario:{stamp}"),
            "sub-scenario",
            "Pack Chapel",
            None,
            &harbour,
            &Placement {
                stem: format!("{stamp}-community"),
                id: format!("{stamp}-community"),
            },
            &install_root,
            &install_scenarios,
            &install_rulesets,
            &install_art,
        )
        .expect("install scenario");
        let installed_ruleset = apply_library_install(
            &ruleset_package.bytes,
            &ruleset_package.sha256,
            1,
            &format!("ruleset:{stamp}"),
            "sub-ruleset",
            "Harbour Pack",
            None,
            &[],
            &Placement {
                stem: format!("{stamp}-community"),
                id: format!("{stamp}-community"),
            },
            &install_root,
            &install_scenarios,
            &install_rulesets,
            &install_art,
        )
        .expect("install ruleset");
        let installed_yaml =
            std::fs::read_to_string(install_scenarios.join(&installed_scenario.file)).unwrap();
        assert!(
            installed_yaml.contains(&format!("id: {stamp}-community")),
            "{installed_yaml}"
        );
        assert!(
            install_scenarios
                .join(format!("{stamp}-community.art/cover.png"))
                .is_file()
        );
        let installed_book: Value = serde_json::from_str(
            &std::fs::read_to_string(install_rulesets.join(&installed_ruleset.file)).unwrap(),
        )
        .unwrap();
        assert_eq!(installed_book["id"], format!("{stamp}-community"));

        crate::hold::set_test_content_root(None);
        let _ = std::fs::remove_dir_all(content);
        let _ = std::fs::remove_dir_all(install_root);
    }
}
