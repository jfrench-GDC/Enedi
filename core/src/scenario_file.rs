//! The one way a scenario file is saved.
//!
//! A scenario is its text and, when it names one, the journal beside it. Every
//! writer comes through [`write`]: the importer must accept the text first, the
//! file must still be the one the writer read, and the two files change
//! together or not at all.

use crate::content;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// A scenario as it lies on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub text: String,
    /// The name and text of the file `journal_file` names.
    pub journal: Option<(String, String)>,
}

impl Source {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            journal: None,
        }
    }

    /// Changes when either file does.
    pub fn revision(&self) -> String {
        let mut hash = Sha256::new();
        hash.update((self.text.len() as u64).to_le_bytes());
        hash.update(self.text.as_bytes());
        if let Some((name, text)) = &self.journal {
            hash.update((name.len() as u64).to_le_bytes());
            hash.update(name.as_bytes());
            hash.update(text.as_bytes());
        }
        hash.finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

/// What the writer believes is on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expect<'a> {
    /// Nothing has this name yet.
    New,
    /// The file still has the revision the writer read.
    Revision(&'a str),
}

pub const CHANGED: &str = "This scenario changed on disk. Reload it before applying this draft.";
pub const TAKEN: &str = "A scenario with that file name already exists. Choose another name.";

/// One document in `yaml` or `json`, with the journal inside it. A page can do
/// this with the text it already read.
pub fn exported(source: &Source, encoding: &str) -> Result<String, String> {
    let journal = source.journal.as_ref().map(|(_, text)| text.as_str());
    let mut read = report(&content::import_scenario_parts(&source.text, journal))?;
    if let Some(document) = read["document"].as_object_mut() {
        document.remove("journal_file");
    }
    let written = report(&content::export_scenario(
        &read["document"].to_string(),
        encoding,
    ))?;
    written["body"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "The scenario writer returned no document.".into())
}

fn report(text: &str) -> Result<Value, String> {
    let report: Value = serde_json::from_str(text).map_err(|err| err.to_string())?;
    if report["ok"] == true {
        return Ok(report);
    }
    let problems: Vec<String> = report["diagnostics"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            format!(
                "{}: {}",
                row["path"].as_str().unwrap_or("/"),
                row["message"].as_str().unwrap_or("")
            )
        })
        .collect();
    Err(problems.join("; "))
}

#[cfg(not(target_arch = "wasm32"))]
pub use disk::{
    asset_folder, copy, export, free_name, import, open, read, remove, save, shelf, write, SHELVES,
};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use disk::{library_path, replace_all};

#[cfg(not(target_arch = "wasm32"))]
mod disk {
    use super::{Expect, Source, CHANGED, TAKEN};
    use crate::content;
    use serde_json::{json, Value};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    /// The folders beside a scenario that hold its files.
    pub const SHELVES: &[&str] = &["art", "locations", "portraits", "icons", "audio", "docs"];

    /// Two saves in one process take turns, so both cannot pass the same check.
    static SAVING: Mutex<()> = Mutex::new(());

    pub fn read(path: &Path) -> Result<Source, String> {
        let _timed = crate::measure::span(crate::measure::Work::LoadFile);
        let text = fs::read_to_string(path).map_err(|err| err.to_string())?;
        let journal = journal_name(&text)
            .filter(|name| content::sibling_file_name(name))
            .and_then(|name| {
                let words = fs::read_to_string(path.with_file_name(&name)).ok()?;
                Some((name, words))
            });
        Ok(Source { text, journal })
    }

    /// Save `next` and give back its revision. A refusal leaves both files as
    /// they were. A journal that `next` leaves out keeps its text on disk.
    pub fn write(path: &Path, next: &Source, expect: Expect) -> Result<String, String> {
        let _timed = crate::measure::span(crate::measure::Work::SaveFile);
        let _turn = SAVING.lock().unwrap_or_else(|err| err.into_inner());
        let mut next = next.clone();
        let named = journal_name(&next.text);
        if let Some((name, _)) = &next.journal {
            if !content::sibling_file_name(name) || named.as_deref() != Some(name) {
                return Err("journal_file must name the journal file saved with this scenario. Nothing was saved.".into());
            }
            if path.file_name().and_then(|own| own.to_str()) == Some(name) {
                return Err(
                    "journal_file cannot be the scenario itself. Nothing was saved.".into(),
                );
            }
        }
        match expect {
            Expect::New if path.exists() => return Err(TAKEN.into()),
            Expect::New => {}
            Expect::Revision(revision) => {
                if read(path).map_err(|_| CHANGED)?.revision() != revision {
                    return Err(CHANGED.into());
                }
            }
        }
        let mut writes: Vec<(PathBuf, String)> = Vec::new();
        match (
            &next.journal,
            named.filter(|name| content::sibling_file_name(name)),
        ) {
            (Some((name, words)), _) => {
                let beside = path.with_file_name(name);
                if expect == Expect::New && beside.exists() {
                    return Err(format!("{name} already exists. Nothing was saved."));
                }
                writes.push((beside, words.clone()));
            }
            (None, Some(name)) => {
                next.journal = fs::read_to_string(path.with_file_name(&name))
                    .ok()
                    .map(|words| (name, words));
            }
            (None, None) => {}
        }
        content::check_table_text(
            &next.text,
            next.journal.as_ref().map(|(_, words)| words.as_str()),
        )?;
        writes.push((path.to_path_buf(), next.text.clone()));
        replace_all(&writes)?;
        Ok(next.revision())
    }

    /// Every scenario in a host's library, as a page reads it.
    pub fn shelf(root: &Path) -> Value {
        let mut files: Vec<Value> = fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| open(root, entry.file_name().to_str()?).ok())
            .collect();
        files.sort_by(|a, b| a["file"].as_str().cmp(&b["file"].as_str()));
        json!({ "files": files })
    }

    /// One scenario, its journal, and the revision a later save must name.
    pub fn open(root: &Path, name: &str) -> Result<Value, String> {
        let path = library_path(root, name)?;
        let source = read(&path).map_err(|_| "that scenario is not in the library")?;
        let mut file = json!({"file": name, "text": source.text, "revision": source.revision()});
        if let Some((journal, words)) = source.journal {
            file["journal_file"] = json!(journal);
            file["journal_text"] = json!(words);
        }
        Ok(file)
    }

    /// Save what a page wrote. Without a `revision` it is a new file, so a page
    /// that never read a scenario cannot replace one.
    pub fn save(root: &Path, body: &Value) -> Result<Value, String> {
        let words = |key: &str| body.get(key).and_then(Value::as_str);
        let name = words("file").unwrap_or("");
        let path = library_path(root, name)?;
        let next = Source {
            text: words("text")
                .filter(|text| !text.trim().is_empty())
                .ok_or("The scenario writer returned no document.")?
                .to_string(),
            journal: words("journal_file")
                .zip(words("journal_text"))
                .map(|(name, text)| (name.to_string(), text.to_string())),
        };
        fs::create_dir_all(root).map_err(|err| err.to_string())?;
        let revision = write(
            &path,
            &next,
            words("revision").map_or(Expect::New, Expect::Revision),
        )?;
        let id = path.file_stem().and_then(|stem| stem.to_str());
        Ok(json!({"ok": true, "file": name, "id": id, "revision": revision}))
    }

    /// Take a scenario out of the library. Its journal and folders stay, and
    /// [`free_name`] keeps their name from being reused. `body` names the `file`
    /// and the `revision` the page last read.
    pub fn remove(root: &Path, body: &Value) -> Result<Value, String> {
        let _turn = SAVING.lock().unwrap_or_else(|err| err.into_inner());
        let path = library_path(root, body["file"].as_str().unwrap_or(""))?;
        let held = read(&path).map_err(|_| "that scenario is not in the library")?;
        if body["revision"].as_str() != Some(held.revision().as_str()) {
            return Err(CHANGED.into());
        }
        fs::remove_file(&path).map_err(|err| err.to_string())?;
        Ok(json!({"ok": true}))
    }

    /// `quay.yaml` keeps its pictures in `quay.art`.
    pub fn asset_folder(scenario: &Path, kind: &str) -> PathBuf {
        scenario.with_extension(kind)
    }

    /// The first unused name for a new scenario. A folder left by a scenario
    /// that is gone may still hold someone's files, so that name is taken too:
    /// a write that fails can then remove everything under its own name.
    pub fn free_name(root: &Path, stem: &str) -> String {
        let taken = |stem: &str| {
            let path = root.join(format!("{stem}.yaml"));
            path.exists()
                || root.join(format!("{stem}.yml")).exists()
                || root.join(format!("{stem}_journal.yaml")).exists()
                || SHELVES
                    .iter()
                    .any(|kind| asset_folder(&path, kind).is_dir())
        };
        std::iter::once(stem.to_string())
            .chain((2..).map(|n| format!("{stem}-{n}")))
            .find(|name| !taken(name))
            .expect("an unused name")
    }

    /// Copy a whole scenario under a new id: every field, the journal, and the
    /// files on its shelves. `body` names `file`, `id`, `title` and `credit`.
    pub fn copy(root: &Path, body: &Value) -> Result<Value, String> {
        let words = |key: &str| body.get(key).and_then(Value::as_str).unwrap_or("").trim();
        let from = library_path(root, words("file"))?;
        if crate::pack_harvest::slug(words("id")).is_empty() {
            return Err("Name the copy first.".into());
        }
        let source = read(&from).map_err(|_| "that scenario is not in the library")?;
        let id = add(root, &from, source, |map| {
            map.insert("id".into(), words("id").into());
            if !words("title").is_empty() {
                map.insert("title".into(), words("title").into());
            }
            let Some(credit) = body.get("credit").and_then(Value::as_object) else {
                return;
            };
            for key in ["designer", "author", "publisher", "developer"] {
                match credit.get(key).and_then(Value::as_str).map(str::trim) {
                    Some(who) if !who.is_empty() => {
                        map.insert(key.into(), who.into());
                    }
                    _ => {
                        map.remove(key);
                    }
                }
            }
        })?;
        opened(root, &id)
    }

    /// Bring a YAML or JSON scenario from anywhere on this computer into the
    /// library, with the journal and folders beside it. It keeps its id when the
    /// library has none like it. `body` names `path`.
    pub fn import(root: &Path, body: &Value) -> Result<Value, String> {
        let from = crate::pack_launch::expand_home(
            body.get("path")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim(),
        );
        let known = from
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                ["yaml", "yml", "json"].contains(&ext.to_ascii_lowercase().as_str())
            });
        if !known {
            return Err("Choose a YAML or JSON scenario file.".into());
        }
        let source =
            read(&from).map_err(|err| format!("{} could not be read: {err}", from.display()))?;
        let id = add(root, &from, source, |_| {})?;
        opened(root, &id)
    }

    /// Write one scenario into a new folder under `to`: one document with its
    /// journal inside, and its files beside it. [`import`] reads it back.
    pub fn export(root: &Path, file: &str, encoding: &str, to: &Path) -> Result<PathBuf, String> {
        let from = library_path(root, file)?;
        let source = read(&from).map_err(|_| "that scenario is not in the library")?;
        let text = super::exported(&source, encoding)?;
        let stem = from
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("scenario");
        let folder = std::iter::once(to.join(stem))
            .chain((2..).map(|n| to.join(format!("{stem}-{n}"))))
            .find(|folder| !folder.exists())
            .expect("an unused folder");
        let path = folder.join(format!("{stem}.{encoding}"));
        let written = fs::create_dir_all(&folder)
            .and_then(|()| copy_shelves(&from, &path))
            .and_then(|()| fs::write(&path, text));
        if let Err(err) = written {
            let _ = fs::remove_dir_all(&folder);
            return Err(format!("The scenario could not be exported: {err}"));
        }
        Ok(path)
    }

    /// [`open`], and the files the scenario names that did not come with it.
    fn opened(root: &Path, id: &str) -> Result<Value, String> {
        let name = format!("{id}.yaml");
        let mut made = open(root, &name)?;
        let document: serde_yaml::Value =
            crate::yaml_out::read(made["text"].as_str().unwrap_or("")).unwrap_or_default();
        let mut named = Vec::new();
        assets_named(&document, &format!("{name}|"), &mut named);
        named.retain(|file| {
            !SHELVES
                .iter()
                .any(|kind| asset_folder(&root.join(&name), kind).join(file).is_file())
        });
        named.sort();
        named.dedup();
        made["id"] = json!(id);
        made["missing"] = json!(named);
        Ok(made)
    }

    /// Add `source` to the library under the id that `edit` leaves in it, or the
    /// next free one. The scenario is written last, so an addition that stops
    /// part way leaves nothing.
    fn add(
        root: &Path,
        from: &Path,
        source: Source,
        edit: impl FnOnce(&mut serde_yaml::Mapping),
    ) -> Result<String, String> {
        let mut document: serde_yaml::Value = crate::yaml_out::read(&source.text)
            .map_err(|err| format!("The scenario could not be read: {err}"))?;
        let map = document
            .as_mapping_mut()
            .ok_or("The file is not a scenario document.")?;
        edit(map);
        let wanted = crate::pack_harvest::slug(
            map.get("id")
                .and_then(serde_yaml::Value::as_str)
                .unwrap_or(""),
        );
        if wanted.is_empty() {
            return Err("/id: the scenario needs an id. Nothing was saved.".into());
        }
        fs::create_dir_all(root).map_err(|err| err.to_string())?;
        let id = free_name(root, &wanted);
        let to = root.join(format!("{id}.yaml"));
        map.insert("id".into(), id.clone().into());
        map.remove("built_in");
        let journal = source.journal.map(|(_, text)| {
            let name = format!("{id}_journal.yaml");
            map.insert("journal_file".into(), name.clone().into());
            (name, text)
        });
        let stem = from
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("");
        for ext in ["yaml", "yml", "json"] {
            point_at_copy(
                &mut document,
                &format!("{stem}.{ext}|"),
                &format!("{id}.yaml|"),
            );
        }
        let next = Source {
            text: format!(
                "# Copied by the scenario editor.\n{}",
                crate::yaml_out::to_string(&document)?
            ),
            journal,
        };
        let added = copy_shelves(from, &to)
            .map_err(|err| err.to_string())
            .and_then(|()| write(&to, &next, Expect::New));
        if let Err(err) = added {
            for kind in SHELVES {
                let _ = fs::remove_dir_all(asset_folder(&to, kind));
            }
            return Err(err);
        }
        Ok(id)
    }

    fn copy_shelves(from: &Path, to: &Path) -> std::io::Result<()> {
        SHELVES
            .iter()
            .map(|kind| (asset_folder(from, kind), asset_folder(to, kind)))
            .filter(|(from, _)| from.is_dir())
            .try_for_each(|(from, to)| copy_folder(&from, &to))
    }

    fn assets_named(value: &serde_yaml::Value, prefix: &str, found: &mut Vec<String>) {
        match value {
            serde_yaml::Value::String(text) => {
                found.extend(text.strip_prefix(prefix).map(str::to_string));
            }
            serde_yaml::Value::Sequence(rows) => {
                rows.iter().for_each(|row| assets_named(row, prefix, found));
            }
            serde_yaml::Value::Mapping(map) => {
                map.values()
                    .for_each(|row| assets_named(row, prefix, found));
            }
            _ => {}
        }
    }

    /// An asset reference is `scenario.yaml|picture.png`.
    fn point_at_copy(value: &mut serde_yaml::Value, from: &str, to: &str) {
        match value {
            serde_yaml::Value::String(text) => {
                if let Some(rest) = text.strip_prefix(from) {
                    *text = format!("{to}{rest}");
                }
            }
            serde_yaml::Value::Sequence(rows) => {
                rows.iter_mut().for_each(|row| point_at_copy(row, from, to));
            }
            serde_yaml::Value::Mapping(map) => {
                map.values_mut()
                    .for_each(|row| point_at_copy(row, from, to));
            }
            _ => {}
        }
    }

    fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let target = to.join(entry.file_name());
            let kind = entry.file_type()?;
            if kind.is_dir() {
                copy_folder(&entry.path(), &target)?;
            } else if kind.is_file() {
                fs::copy(entry.path(), target)?;
            }
        }
        Ok(())
    }

    pub(crate) fn library_path(root: &Path, name: &str) -> Result<PathBuf, String> {
        if !content::sibling_file_name(name)
            || name.contains('\\')
            || !(name.ends_with(".yaml") || name.ends_with(".yml"))
        {
            return Err("Choose a scenario from the local library.".into());
        }
        Ok(root.join(name))
    }

    fn journal_name(text: &str) -> Option<String> {
        let value: serde_yaml::Value = crate::yaml_out::read(text).ok()?;
        let name = value.get("journal_file")?.as_str()?.trim();
        (!name.is_empty()).then(|| name.to_string())
    }

    /// Replace every file, or put back the ones already replaced.
    pub(crate) fn replace_all<T: AsRef<[u8]>>(writes: &[(PathBuf, T)]) -> Result<(), String> {
        let part = |path: &Path| PathBuf::from(format!("{}.part", path.display()));
        let clear = || {
            for (path, _) in writes {
                let _ = fs::remove_file(part(path));
            }
        };
        for (path, text) in writes {
            if let Err(err) = fs::write(part(path), text) {
                clear();
                return Err(format!("{} could not be saved: {err}", path.display()));
            }
        }
        let mut before: Vec<(&Path, Option<Vec<u8>>)> = Vec::new();
        for (path, _) in writes {
            let old = fs::read(path).ok();
            if let Err(err) = fs::rename(part(path), path) {
                clear();
                for (path, old) in before {
                    let _ = match old {
                        Some(bytes) => fs::write(path, bytes),
                        None => fs::remove_file(path),
                    };
                }
                return Err(format!("{} could not be saved: {err}", path.display()));
            }
            before.push((path, old));
        }
        Ok(())
    }
}
