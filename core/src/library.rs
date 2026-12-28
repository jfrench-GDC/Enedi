//! Community work on this machine: building a package, opening one, and the
//! library it is installed into.
//!
//! An update or a roll back first keeps the copy it replaces, with any edits
//! made to it. A campaign started on version 1 goes on playing version 1 until
//! it is moved on purpose.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::packages::{check_content, dependencies, Dependency, Edition, Pin, PACKAGE_FORMAT};

pub const MAX_PACKAGE: usize = 100 * 1024 * 1024;
const MAX_UNPACKED: u64 = 300 * 1024 * 1024;
const MAX_FILES: usize = 2000;
/// The owner name for pictures every scenario and rule set can use.
const SHARED: &str = "library.yaml";
/// What the store accepts inside a package. PDFs and web pages stay out.
pub const ALLOWED: &[&str] = &[
    "yaml", "yml", "json", "md", "txt", "png", "jpg", "jpeg", "webp", "gif", "ogg", "mp3", "wav",
    "m4a", "aac", "flac", "webm",
];
const IMAGES: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];

/// Finds the file behind an `owner.yaml|name.png` reference.
pub type Pictures<'a> = &'a dyn Fn(&str, &str) -> Option<PathBuf>;

/// A saved scenario or rule set to package.
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub id: String,
    pub title: String,
    pub file: String,
    pub art: String,
    pub ruleset: String,
}

/// A community item added to this machine.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Installed {
    pub listing_key: String,
    pub submission_id: String,
    pub version: i64,
    pub kind: String,
    pub local_id: String,
    pub file: String,
    pub title: String,
    pub item_id: String,
    /// Listing keys of the rule sets this one plays on.
    pub dependencies: Vec<String>,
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

// ---- Packages -----------------------------------------------------------------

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
///
/// `needs` names the listing of a rule set that is not built in.
pub fn package_scenario(
    scene: &Source,
    needs: &[Dependency],
    shelf: &Shelf,
    picture: Pictures,
    built_in: &dyn Fn(&str) -> bool,
) -> Result<Package, String> {
    if scene.file.is_empty() {
        return Err("Save the scenario before submitting it.".into());
    }
    let dir = &shelf.scenarios;
    let path = dir.join(&scene.file);
    let mut yaml = std::fs::read_to_string(&path)
        .map_err(|_| "Save the scenario before submitting it.".to_string())?;
    check_content("scenario", &yaml, needs, built_in)?;
    let stem = Path::new(&scene.file)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_string();
    let mut packer = Packer::new();
    if let Some(journal) = journal_file(&yaml) {
        let bytes = std::fs::read(dir.join(&journal))
            .map_err(|_| format!("The journal file {journal} is missing."))?;
        packer.add(journal, bytes);
    }
    let mut cover = None;
    for (start, end, owner, name) in picture_refs(&yaml).into_iter().rev() {
        let local = format!("{stem}.art/{name}");
        if owner != scene.file {
            if let Some(source) = picture(&owner, &name) {
                packer.add_file(local.clone(), &source);
                yaml.replace_range(start..end, &format!("{}|{name}", scene.file));
            }
        }
        if scene.art.ends_with(&format!("|{name}")) {
            cover = Some(local);
        }
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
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
                if let Some(source) = picture(owner, name) {
                    packer.add_file(found.clone(), &source);
                }
            }
        }
    }
    packer.add(scene.file.clone(), yaml.into_bytes());
    packer.finish(json!({
        "format": if needs.is_empty() { 1 } else { PACKAGE_FORMAT },
        "dependencies": needs,
        "kind": "scenario",
        "item_id": scene.id,
        "title": scene.title,
        "main": scene.file,
        "ruleset": scene.ruleset,
        "cover": cover,
    }))
}

/// The sibling file a scenario keeps its journal in.
fn journal_file(yaml: &str) -> Option<String> {
    let name = top_level(yaml, "journal_file")?;
    (!name.is_empty() && !name.contains(['/', '\\']) && !name.starts_with('.')).then_some(name)
}

/// Package a saved custom rule set and the pictures it points at.
pub fn package_ruleset(book: &Source, shelf: &Shelf, picture: Pictures) -> Result<Package, String> {
    let file = book.file.clone();
    let path = shelf.rulesets.join(&file);
    let text = std::fs::read_to_string(&path)
        .map_err(|_| "Save the rule set before submitting it.".to_string())?;
    check_content("ruleset", &text, &[], |_| true)?;
    let mut packer = Packer::new();
    let mut cover = None;
    for (_, _, owner, name) in picture_refs(&text) {
        if let Some(source) = picture(&owner, &name) {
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
        "title": book.title,
        "main": file,
        "cover": cover,
    }))
}

// ---- Install --------------------------------------------------------------------

impl Unpacked {
    /// The package's own text for its main file.
    fn main_text(&self) -> Option<&str> {
        let main = self.manifest.get("main").and_then(Value::as_str)?;
        let (_, bytes) = self.files.iter().find(|(name, _)| name == main)?;
        std::str::from_utf8(bytes).ok()
    }
}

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

pub fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|err| format!("Could not write to your library: {err}"))?;
    }
    std::fs::write(path, bytes).map_err(|err| format!("Could not write to your library: {err}"))
}

/// Rewrite a top-level `key:` of a scenario document.
fn set_top_level(yaml: &str, key: &str, value: &str) -> String {
    let value = crate::yaml_out::to_string(&value).unwrap_or_else(|_| value.to_string());
    let value = value.trim_end();
    let mut done = false;
    yaml.lines()
        .map(|line| {
            if !done
                && line
                    .strip_prefix(key)
                    .is_some_and(|rest| rest.starts_with(':'))
            {
                done = true;
                format!("{key}: {value}")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

fn top_level(yaml: &str, key: &str) -> Option<String> {
    let value: serde_yaml::Value = crate::yaml_out::read(yaml).ok()?;
    Some(value.get(key)?.as_str()?.trim().to_string())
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

/// Write a scenario package into the scenarios folder. Returns the YAML file
/// name. `rulesets` maps the ids the package uses to the ones on this machine.
pub fn install_scenario(
    package: &Unpacked,
    placement: &Placement,
    rulesets: &[(String, String)],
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
    if top_level(&text, "id").as_deref() != Some(placement.id.as_str()) {
        text = set_top_level(&text, "id", &placement.id);
    }
    if let Some(ruleset) = top_level(&text, "ruleset") {
        if let Some((_, local)) = rulesets.iter().find(|(id, _)| *id == ruleset) {
            text = set_top_level(&text, "ruleset", local);
        }
    }
    if let Some(journal) = journal_file(&text) {
        let (_, data) = package
            .files
            .iter()
            .find(|(name, _)| *name == journal)
            .ok_or("The scenario's journal file is missing from the package.")?;
        let local = format!("{}.journal.{}", placement.stem, ext(&journal));
        write_file(&dir.join(&local), data)?;
        text = set_top_level(&text, "journal_file", &local);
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
                text.replace_range(start..end, &format!("{}|{stored}", SHARED));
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

// ---- Library ------------------------------------------------------------------

/// A downloaded package.
pub struct Fetched {
    pub bytes: Vec<u8>,
    pub version: i64,
    /// Submission ids for the listings it needs, by listing key.
    pub needs: BTreeMap<String, String>,
}

/// One thing to add to the library.
#[derive(Clone)]
pub struct Wanted {
    pub submission_id: String,
    pub listing_key: String,
    pub kind: String,
    pub item_id: String,
    pub title: String,
    /// The earliest version that will do.
    pub least: i64,
    /// `/install`, or `/download` for a reviewer trying unapproved work.
    pub route: &'static str,
}

/// What this machine already holds.
pub struct Library {
    pub shelf: Shelf,
    pub installed: Vec<Installed>,
    /// Newest approved submission of each listing, by listing key.
    pub listed: BTreeMap<String, String>,
    pub scenario_ids: BTreeSet<String>,
    pub ruleset_ids: BTreeSet<String>,
    pub built_in: BTreeSet<String>,
}

impl Library {
    fn placement(&self, want: &Wanted) -> Placement {
        let previous = self
            .installed
            .iter()
            .find(|row| row.listing_key == want.listing_key);
        let (folder, ids) = if want.kind == "scenario" {
            (&self.shelf.scenarios, &self.scenario_ids)
        } else {
            (&self.shelf.rulesets, &self.ruleset_ids)
        };
        let files = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| Some(entry.path().file_stem()?.to_str()?.to_string()))
            .collect();
        place(&want.item_id, previous, ids, &files)
    }

    /// Add a package and the rule sets it needs. Everything is fetched and
    /// checked before the library changes, and a copy it replaces is kept.
    pub fn add(
        &mut self,
        want: &Wanted,
        fetch: &dyn Fn(&str, &str) -> Result<Fetched, String>,
    ) -> Result<Installed, String> {
        let got = fetch(&want.submission_id, want.route)?;
        if got.version < want.least {
            return Err(format!(
                "This needs {} version {} or later. The Shop has version {}.",
                want.title, want.least, got.version
            ));
        }
        let package = unpack(&got.bytes)?;
        let told = |name: &str| package.manifest.get(name).and_then(Value::as_str);
        if told("kind").is_some_and(|kind| kind != want.kind) {
            return Err("The package does not match its listing.".into());
        }
        let needs = dependencies(&package.manifest)?;
        let main = package
            .main_text()
            .ok_or("The package's main file is missing.")?;
        check_content(&want.kind, main, &needs, |id| self.built_in.contains(id))?;

        let mut rulesets = Vec::new();
        for need in &needs {
            let held = self
                .installed
                .iter()
                .find(|row| row.listing_key == need.listing_key && row.version >= need.version)
                .cloned();
            let row = match held {
                Some(row) => row,
                None => {
                    let id = got
                        .needs
                        .get(&need.listing_key)
                        .or_else(|| self.listed.get(&need.listing_key))
                        .cloned()
                        .ok_or_else(|| {
                            format!(
                                "This needs {} version {} or later, which is not in the Shop.",
                                need.title, need.version
                            )
                        })?;
                    self.add(
                        &Wanted {
                            submission_id: id,
                            listing_key: need.listing_key.clone(),
                            kind: need.kind.clone(),
                            item_id: need.item_id.clone(),
                            title: need.title.clone(),
                            least: need.version,
                            route: "/install",
                        },
                        fetch,
                    )?
                }
            };
            rulesets.push((need.id.clone(), row.local_id));
        }

        let placement = self.placement(want);
        let staging = self.shelf.kept.join(format!("adding-{}", placement.stem));
        let _ = std::fs::remove_dir_all(&staging);
        let staged = Shelf::at(&staging);
        let row = self.stage(want, &package, &placement, &rulesets, &staged);
        let done = row.and_then(|mut row| {
            row.version = got.version;
            row.dependencies = needs.iter().map(|need| need.listing_key.clone()).collect();
            let previous = self
                .installed
                .iter()
                .find(|other| other.listing_key == want.listing_key);
            self.shelf.replace(previous, &row, &staged)?;
            Ok(row)
        });
        let _ = std::fs::remove_dir_all(&staging);
        let row = done?;
        self.installed
            .retain(|other| other.listing_key != row.listing_key);
        self.installed.push(row.clone());
        Ok(row)
    }

    fn stage(
        &self,
        want: &Wanted,
        package: &Unpacked,
        placement: &Placement,
        rulesets: &[(String, String)],
        staged: &Shelf,
    ) -> Result<Installed, String> {
        const UNREADABLE: &str =
            "It downloaded, but Studio couldn't open it. Report it so the seller can fix it.";
        let file = if want.kind == "scenario" {
            let file = install_scenario(package, placement, rulesets, &staged.scenarios)?;
            let path = staged.scenarios.join(&file);
            let report = crate::content::import_scenario_file(&path.to_string_lossy());
            let report: Value = serde_json::from_str(&report).map_err(|_| UNREADABLE)?;
            if report.get("ok") != Some(&json!(true)) {
                return Err(UNREADABLE.into());
            }
            file
        } else {
            install_ruleset(package, placement, &staged.rulesets, &staged.art)?
        };
        Ok(Installed {
            listing_key: want.listing_key.clone(),
            submission_id: want.submission_id.clone(),
            version: 0,
            kind: want.kind.clone(),
            local_id: placement.id.clone(),
            file,
            title: want.title.clone(),
            item_id: want.item_id.clone(),
            dependencies: Vec::new(),
        })
    }

    /// Put a kept version back in the library.
    pub fn roll_back(&mut self, key: &str, version: i64) -> Result<Installed, String> {
        let current = self
            .installed
            .iter()
            .find(|row| row.listing_key == key)
            .ok_or("That is not in your library.")?;
        let (row, kept) = self
            .shelf
            .kept_row(key, version)
            .ok_or_else(|| format!("Version {version} is no longer on this computer."))?;
        self.shelf.replace(Some(current), &row, &kept)?;
        self.installed.retain(|other| other.listing_key != key);
        self.installed.push(row.clone());
        Ok(row)
    }
}

/// The folders installed work lives in.
#[derive(Clone, Debug)]
pub struct Shelf {
    pub scenarios: PathBuf,
    pub rulesets: PathBuf,
    /// Pictures an installed rule set brought with it.
    pub art: PathBuf,
    /// Earlier versions, by listing and version.
    pub kept: PathBuf,
}

impl Shelf {
    /// A shelf with the same layout inside one folder.
    pub fn at(root: &Path) -> Self {
        Self {
            scenarios: root.join("scenarios"),
            rulesets: root.join("rulesets"),
            art: root.join("scenarios").join("library.art"),
            kept: root.join("editions"),
        }
    }

    fn slot(&self, listing_key: &str, version: i64) -> PathBuf {
        self.kept
            .join(safe_stem(listing_key))
            .join(format!("v{version}"))
    }

    /// The versions kept beside the installed one, oldest first.
    pub fn versions(&self, listing_key: &str) -> Vec<i64> {
        let mut out: Vec<i64> = std::fs::read_dir(self.kept.join(safe_stem(listing_key)))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().to_str()?.strip_prefix('v')?.parse().ok())
            .collect();
        out.sort_unstable();
        out
    }

    /// Copy the installed files of `row` from this shelf to `to`.
    pub fn copy(&self, row: &Installed, to: &Shelf) -> Result<(), String> {
        let stem = Path::new(&row.file)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.is_empty())
            .ok_or("The installed copy has no file name.")?;
        if row.kind == "scenario" {
            let prefix = format!("{stem}.");
            let journal = format!("{stem}.journal.");
            copy_matching(&self.scenarios, &to.scenarios, |name, is_dir| {
                name.starts_with(if is_dir { &prefix } else { &journal })
            })?;
            copy_file(
                &self.scenarios.join(&row.file),
                &to.scenarios.join(&row.file),
            )
        } else {
            let prefix = format!("{}-", row.local_id);
            copy_matching(&self.art, &to.art, |name, _| name.starts_with(&prefix))?;
            copy_file(&self.rulesets.join(&row.file), &to.rulesets.join(&row.file))
        }
    }

    /// Keep the library's copy of `row` before something replaces it.
    pub fn keep(&self, row: &Installed) -> Result<(), String> {
        let slot = self.slot(&row.listing_key, row.version);
        let part = slot.with_extension("part");
        remove_dir(&part)?;
        self.copy(row, &Shelf::at(&part))?;
        let note = serde_json::to_string_pretty(row).map_err(|err| err.to_string())?;
        std::fs::write(part.join("edition.json"), note).map_err(disk)?;
        remove_dir(&slot)?;
        std::fs::rename(&part, &slot).map_err(disk)
    }

    /// The record of a kept version, and the shelf it is on.
    pub fn kept_row(&self, listing_key: &str, version: i64) -> Option<(Installed, Shelf)> {
        let slot = self.slot(listing_key, version);
        let text = std::fs::read_to_string(slot.join("edition.json")).ok()?;
        let row: Installed = serde_json::from_str(&text).ok()?;
        Some((row, Shelf::at(&slot)))
    }

    /// Put `next`, already unpacked on `from`, in place of `previous`. When a
    /// file cannot be written, the previous copy goes back.
    pub fn replace(
        &self,
        previous: Option<&Installed>,
        next: &Installed,
        from: &Shelf,
    ) -> Result<(), String> {
        if let Some(previous) = previous {
            self.keep(previous)?;
        }
        let Err(err) = from.copy(next, self) else {
            return Ok(());
        };
        if let Some((row, kept)) =
            previous.and_then(|row| self.kept_row(&row.listing_key, row.version))
        {
            kept.copy(&row, self)?;
        }
        Err(err)
    }
}

/// What a campaign started now from `file` would play.
pub fn current_pin(file: &str, installed: &[Installed]) -> Option<Pin> {
    let row = installed
        .iter()
        .find(|row| row.kind == "scenario" && row.file == file)?;
    Some(Pin {
        scenario: edition(row),
        dependencies: row
            .dependencies
            .iter()
            .filter_map(|key| installed.iter().find(|other| &other.listing_key == key))
            .map(edition)
            .collect(),
    })
}

fn edition(row: &Installed) -> Edition {
    Edition {
        listing_key: row.listing_key.clone(),
        kind: row.kind.clone(),
        local_id: row.local_id.clone(),
        version: row.version,
    }
}

/// Lay out the exact versions `pin` names in `out`, beside the rest of the
/// library's rule sets. Returns the scenario file to play, or `None` when the
/// library already holds those versions.
pub fn pinned_content(
    shelf: &Shelf,
    installed: &[Installed],
    pin: &Pin,
    out: &Path,
) -> Result<Option<PathBuf>, String> {
    let held = |edition: &Edition| {
        installed
            .iter()
            .find(|row| row.listing_key == edition.listing_key && row.version == edition.version)
    };
    let editions: Vec<&Edition> = std::iter::once(&pin.scenario)
        .chain(&pin.dependencies)
        .collect();
    if editions.iter().all(|edition| held(edition).is_some()) {
        return Ok(None);
    }
    remove_dir(out)?;
    let to = Shelf::at(out);
    copy_matching(&shelf.rulesets, &to.rulesets, |_, _| true)?;
    let mut scenario = None;
    for edition in editions {
        let (row, from) = match held(edition) {
            Some(row) => (row.clone(), shelf.clone()),
            None => shelf
                .kept_row(&edition.listing_key, edition.version)
                .ok_or_else(|| {
                    format!(
                        "This campaign plays version {} of {}, which is no longer on this computer. \
                         Move the campaign to the installed version from the Shop, or start a new game.",
                        edition.version, edition.local_id
                    )
                })?,
        };
        from.copy(&row, &to)?;
        if row.kind == "scenario" {
            scenario = Some(to.scenarios.join(&row.file));
        }
    }
    scenario
        .map(Some)
        .ok_or_else(|| "This campaign does not name its scenario.".into())
}

/// The campaign saved in `database`, as the native host last stored it.
#[cfg(not(target_arch = "wasm32"))]
pub fn saved_campaign(database: &str, campaign_id: &str) -> Option<Value> {
    if !Path::new(database).is_file() {
        return None;
    }
    let store = crate::store::Store::open(database).ok()?;
    let live = store
        .load_session_host(campaign_id)
        .ok()
        .flatten()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|state| state.get("campaigns")?.get(campaign_id).cloned());
    live.or_else(|| store.load_snapshot(campaign_id).ok())
}

fn disk(err: std::io::Error) -> String {
    format!("Could not write to your library: {err}")
}

fn remove_dir(path: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(path) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(disk(err)),
        _ => Ok(()),
    }
}

fn copy_file(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(disk)?;
    }
    std::fs::copy(from, to).map(|_| ()).map_err(disk)
}

/// Copy the entries of `from` that `wanted(name, is_dir)` picks, folders with
/// everything in them. A missing folder holds nothing.
fn copy_matching(
    from: &Path,
    to: &Path,
    wanted: impl Fn(&str, bool) -> bool,
) -> Result<(), String> {
    let entries = match std::fs::read_dir(from) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(disk(err)),
    };
    for entry in entries {
        let entry = entry.map_err(disk)?;
        let (name, path) = (entry.file_name(), entry.path());
        if !wanted(&name.to_string_lossy(), path.is_dir()) {
            continue;
        }
        if path.is_dir() {
            copy_tree(&path, &to.join(&name))?;
        } else {
            copy_file(&path, &to.join(&name))?;
        }
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    copy_matching(from, to, |_, _| true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::listing_key;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("enedi-library-{name}-{}", std::process::id()));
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
            &[],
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

    fn dock(version: i64, needs: &[Dependency]) -> Vec<u8> {
        let yaml = format!(
            "id: dock\ntitle: Dock {version}\nruleset: tidewater\njournal_file: notes.yaml\n\
             starting_location: pier\nlocations:\n- id: pier\n  name: Pier\n"
        );
        let manifest = json!({
            "format": PACKAGE_FORMAT, "kind": "scenario", "item_id": "dock",
            "main": "dock.yaml", "dependencies": needs,
        })
        .to_string();
        zip_of(&[
            ("enedi.json", manifest.as_bytes()),
            ("dock.yaml", yaml.as_bytes()),
            ("notes.yaml", b"journal: []\n"),
            ("dock.art/map.png", b"png"),
        ])
    }

    fn tidewater(version: i64) -> Vec<u8> {
        let manifest = br#"{"kind":"ruleset","item_id":"tidewater","main":"tidewater.json"}"#;
        let json = format!(r#"{{"id":"tidewater","name":"Tidewater {version}"}}"#);
        zip_of(&[
            ("enedi.json", manifest),
            ("tidewater.json", json.as_bytes()),
        ])
    }

    fn want(id: &str, kind: &str, item_id: &str) -> Wanted {
        Wanted {
            submission_id: id.into(),
            listing_key: listing_key("seller-1", kind, item_id),
            kind: kind.into(),
            item_id: item_id.into(),
            title: item_id.into(),
            least: 1,
            route: "/install",
        }
    }

    #[test]
    fn installing_updating_and_rolling_back_keeps_each_version_whole() {
        let dir = temp("lifecycle");
        let shelf = Shelf::at(&dir);
        let rules_key = listing_key("seller-1", "ruleset", "tidewater");
        let need = |version: i64| Dependency {
            kind: "ruleset".into(),
            item_id: "tidewater".into(),
            listing_key: rules_key.clone(),
            version,
            id: "tidewater".into(),
            title: "Tidewater".into(),
        };
        let mut library = Library {
            shelf: shelf.clone(),
            installed: Vec::new(),
            listed: BTreeMap::new(),
            scenario_ids: BTreeSet::new(),
            // Someone's own rule set already has this name.
            ruleset_ids: ["tidewater".to_string()].into(),
            built_in: BTreeSet::new(),
        };
        let fetch = |id: &str, _: &str| -> Result<Fetched, String> {
            let (bytes, version) = match id {
                "dock-1" => (dock(1, &[need(1)]), 1),
                "dock-2" => (dock(2, &[need(2)]), 2),
                "dock-3" => (dock(3, &[need(9)]), 3),
                "dock-4" => (dock(4, &[]), 4),
                "tide-1" => (tidewater(1), 1),
                "tide-2" => (tidewater(2), 2),
                _ => return Err("The download failed (404).".into()),
            };
            let rules = if id == "dock-1" { "tide-1" } else { "tide-2" };
            Ok(Fetched {
                bytes,
                version,
                needs: [(rules_key.clone(), rules.to_string())].into(),
            })
        };
        let text = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap();

        let first = library
            .add(&want("dock-1", "scenario", "dock"), &fetch)
            .unwrap();
        let rules = library.installed[0].clone();
        assert_eq!(rules.local_id, "tidewater-community");
        assert_eq!(first.dependencies, vec![rules_key.clone()]);
        let file = format!("scenarios/{}", first.file);
        assert!(text(&file).contains("ruleset: tidewater-community"));
        assert!(text(&file).contains("journal_file: dock.journal.yaml"));
        assert!(dir.join("scenarios/dock.journal.yaml").is_file());
        assert!(dir.join("scenarios/dock.art/map.png").is_file());

        // An edit to the installed copy survives the update and comes back.
        let edited = text(&file).replace("Dock 1", "My dock");
        std::fs::write(dir.join(&file), &edited).unwrap();
        let second = library
            .add(&want("dock-2", "scenario", "dock"), &fetch)
            .unwrap();
        assert_eq!((second.version, second.file == first.file), (2, true));
        assert!(text(&file).contains("Dock 2"));
        assert!(text("rulesets/tidewater-community.json").contains("Tidewater 2"));
        assert_eq!(library.installed.len(), 2);

        // A version whose needs cannot be met changes nothing.
        let held = library.installed.clone();
        let refused = library
            .add(&want("dock-3", "scenario", "dock"), &fetch)
            .unwrap_err();
        assert!(refused.contains("version 9"), "{refused}");
        let unnamed = library
            .add(&want("dock-4", "scenario", "dock"), &fetch)
            .unwrap_err();
        assert!(unnamed.contains("tidewater"), "{unnamed}");
        assert_eq!(library.installed, held);
        assert!(text(&file).contains("Dock 2"));

        let back = library.roll_back(&first.listing_key, 1).unwrap();
        assert_eq!(back.version, 1);
        assert_eq!(text(&file), edited);
        assert_eq!(shelf.versions(&first.listing_key), vec![1, 2]);
        assert!(library.roll_back(&first.listing_key, 7).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_that_cannot_be_written_puts_the_previous_version_back() {
        let dir = temp("torn");
        let shelf = Shelf::at(&dir.join("library"));
        let staged = Shelf::at(&dir.join("staged"));
        for (at, title) in [(&shelf, "one"), (&staged, "two")] {
            write_file(&at.scenarios.join("dock.yaml"), title.as_bytes()).unwrap();
            write_file(&at.scenarios.join("dock.art/a.png"), title.as_bytes()).unwrap();
        }
        // A folder where the new copy has a file.
        write_file(&staged.scenarios.join("dock.art/b.png"), b"two").unwrap();
        std::fs::create_dir_all(shelf.scenarios.join("dock.art/b.png")).unwrap();
        let row = |version| Installed {
            listing_key: "k".into(),
            version,
            kind: "scenario".into(),
            local_id: "dock".into(),
            file: "dock.yaml".into(),
            ..Installed::default()
        };
        assert!(shelf.replace(Some(&row(1)), &row(2), &staged).is_err());
        for file in ["dock.yaml", "dock.art/a.png"] {
            let text = std::fs::read_to_string(shelf.scenarios.join(file)).unwrap();
            assert_eq!(text, "one", "{file}");
        }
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
}
