//! What is archived or removed, kept beside the scenario files.
//!
//! Archive hides a thing and leaves its file. Delete removes the file.
//! A built-in ruleset has no file of its own, so deleting it only takes it off the shelf.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::model::Studio;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Hold {
    #[serde(default)]
    pub scenarios: BTreeSet<String>,
    #[serde(default)]
    pub assets: BTreeSet<String>,
    #[serde(default)]
    pub books: BTreeSet<String>,
    #[serde(default)]
    pub removed_books: BTreeSet<String>,
}

impl Hold {
    pub fn load() -> Hold {
        Self::load_from(&archive_path())
    }

    pub fn load_from(path: &Path) -> Hold {
        let Ok(text) = fs::read_to_string(path) else {
            return Hold::default();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self) {
        self.save_to(&archive_path());
    }

    pub fn save_to(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, text);
        }
    }
}

pub fn asset_key(scenario_file: &str, name: &str) -> String {
    format!("{scenario_file}|{name}")
}

/// `DM_ENGINE_DIR`, or `DM_PROTOTYPE`, the name it had before the folder was renamed.
fn engine_dir_override() -> Option<String> {
    std::env::var("DM_ENGINE_DIR")
        .or_else(|_| std::env::var("DM_PROTOTYPE"))
        .ok()
}

/// Source tree or packaged Resources folder that holds scenarios, rules, and audio.
pub fn engine_root() -> PathBuf {
    if let Some(path) = engine_dir_override() {
        let path = PathBuf::from(path);
        if path.is_dir() {
            return path;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for path in [
            exe.parent().map(|dir| dir.join("engine")),
            exe.parent()
                .and_then(|dir| dir.parent())
                .map(|dir| dir.join("Resources/engine")),
            exe.parent()
                .and_then(|dir| dir.parent())
                .map(|dir| dir.join("engine")),
        ]
        .into_iter()
        .flatten()
        {
            if path.join("scenarios").is_dir() {
                return path;
            }
        }
    }
    source_tree().join("../engine")
}

/// This crate's folder in the source checkout. A browser build carries no build-machine path.
pub fn source_tree() -> PathBuf {
    #[cfg(target_arch = "wasm32")]
    return PathBuf::from("studio");
    #[cfg(not(target_arch = "wasm32"))]
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// A binary that is not running out of the source tree, and has no `DM_ENGINE_DIR` override.
fn packaged() -> bool {
    is_packaged()
}

/// True when Studio is the packaged Enedi.app (or another install outside this checkout).
/// `cargo run` / `target/release/studio` are not packaged; macOS Keychain ACLs for those
/// binaries often fail to stick across rebuilds.
pub fn is_packaged() -> bool {
    let source = source_tree();
    std::env::current_exe()
        .ok()
        .is_some_and(|exe| !exe.starts_with(&source))
        && engine_dir_override().is_none()
}

/// A Studio-side Python script: bundled beside the engine, or in `studio/` in a checkout.
pub fn studio_script(name: &str) -> PathBuf {
    let engine_dir = engine_root();
    let bundled = engine_dir.join(name);
    if bundled.is_file() {
        return bundled;
    }
    engine_dir.join("..").join("studio").join(name)
}

/// Writable studio data (settings, archive, campaign db). Defaults beside the engine.
pub fn data_root() -> PathBuf {
    if let Ok(path) = std::env::var("DM_DATA") {
        let path = PathBuf::from(path);
        let _ = fs::create_dir_all(&path);
        return path;
    }
    // Packaged binaries keep saves in the user profile. A `cargo run` from
    // the source tree keeps them beside the engine instead.
    if packaged() {
        if let Some(dir) = user_data_dir() {
            let _ = fs::create_dir_all(&dir);
            if dir.is_dir() {
                return dir;
            }
        }
    }
    let path = engine_root().join("data");
    let _ = fs::create_dir_all(&path);
    path
}

#[cfg(test)]
thread_local! {
    static TEST_CONTENT: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

#[cfg(test)]
pub fn set_test_content_root(path: Option<PathBuf>) {
    TEST_CONTENT.with(|slot| *slot.borrow_mut() = path);
}

/// Writable scenarios and rulesets. A packaged build keeps them in the user profile, seeded
/// from the read-only bundle by [`seed_content`]; a source checkout edits the engine in place.
pub fn content_root() -> PathBuf {
    #[cfg(test)]
    {
        if let Some(path) = TEST_CONTENT.with(|slot| slot.borrow().clone()) {
            let _ = fs::create_dir_all(&path);
            return path;
        }
    }
    if let Ok(path) = std::env::var("DM_CONTENT") {
        let path = PathBuf::from(path);
        let _ = fs::create_dir_all(&path);
        return path;
    }
    if packaged() {
        if let Some(dir) = user_data_dir().map(|dir| dir.join("content")) {
            let _ = fs::create_dir_all(&dir);
            if dir.is_dir() {
                return dir;
            }
        }
    }
    engine_root()
}

const SEEDED: &[&str] = &["scenarios", "rulesets"];

fn bundled_file(name: &str) -> bool {
    !(name.starts_with('.')
        || name.ends_with(".bak")
        || name.ends_with(".lock")
        || name.ends_with(".tmp"))
}

fn fingerprint(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:016x}-{}", hash, bytes.len())
}

fn bundled_files(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !bundled_file(&name) || name == "fixtures" {
            continue;
        }
        if path.is_dir() {
            bundled_files(root, &path, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            out.push(rel.to_path_buf());
        }
    }
}

/// Copy bundled scenarios and rulesets into `content`. New files arrive; a bundled file the
/// user has not changed is refreshed; anything the user edited or made is left alone.
pub fn seed_content_into(bundle: &Path, content: &Path) -> usize {
    if bundle == content {
        return 0;
    }
    let manifest_path = content.join(".bundled.json");
    let mut manifest: std::collections::BTreeMap<String, String> =
        fs::read_to_string(&manifest_path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
    let mut files = Vec::new();
    for dir in SEEDED {
        bundled_files(bundle, &bundle.join(dir), &mut files);
    }
    let mut copied = 0;
    for rel in files {
        let key = rel.to_string_lossy().replace('\\', "/");
        let Ok(source) = fs::read(bundle.join(&rel)) else {
            continue;
        };
        let source_print = fingerprint(&source);
        let dest = content.join(&rel);
        let replace = match fs::read(&dest) {
            Err(_) => true,
            Ok(current) => {
                let current_print = fingerprint(&current);
                current_print != source_print && manifest.get(&key) == Some(&current_print)
            }
        };
        if replace {
            if let Some(parent) = dest.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if fs::write(&dest, &source).is_ok() {
                copied += 1;
                manifest.insert(key, source_print);
            }
        } else if !manifest.contains_key(&key)
            && fs::read(&dest).is_ok_and(|current| fingerprint(&current) == source_print)
        {
            manifest.insert(key, source_print);
        }
    }
    if let Ok(text) = serde_json::to_string_pretty(&manifest) {
        let _ = fs::write(manifest_path, text);
    }
    copied
}

/// Seed the user content folder from the bundle. Does nothing from a source checkout.
pub fn seed_content() -> usize {
    seed_content_into(&engine_root(), &content_root())
}

/// Settings folder for a binary that is not running out of the source tree.
fn user_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Some(dir) = std::env::var_os("APPDATA") {
            return Some(PathBuf::from(dir).join("DungeonMaster"));
        }
        return std::env::var_os("USERPROFILE").map(|home| {
            PathBuf::from(home)
                .join("AppData")
                .join("Roaming")
                .join("DungeonMaster")
        });
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join("Library/Application Support/DungeonMaster"))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
            .map(|dir| dir.join("DungeonMaster"))
    }
}

/// Python 3 on this machine. Windows installs usually expose `py` or `python`,
/// not `python3`. UTF-8 mode keeps scenario text from being read as the
/// console code page.
pub fn python_command() -> Command {
    let mut command = Command::new(python_program());
    command.env("DM_CONTENT", content_root());
    command.env("DM_DATA", data_root());
    command.env("PYTHONUTF8", "1");
    command.env("PYTHONIOENCODING", "utf-8");
    command
}

fn python_program() -> String {
    static PROGRAM: OnceLock<String> = OnceLock::new();
    PROGRAM.get_or_init(find_python).clone()
}

/// Interpreters to try, best first: an explicit `DM_PYTHON`, the runtime bundled beside the
/// engine folder, the usual install locations (a Finder launch does not see the shell `PATH`), then `PATH`.
fn python_candidates() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(path) = std::env::var("DM_PYTHON") {
        out.push(path);
    }
    let bundled = engine_root().join("..").join("python");
    for rel in ["bin/python3", "python.exe", "python3.exe"] {
        let path = bundled.join(rel);
        if path.is_file() {
            out.push(path.to_string_lossy().into_owned());
        }
    }
    if cfg!(windows) {
        out.extend(["py", "python", "python3"].map(String::from));
    } else {
        for path in [
            "/opt/homebrew/bin/python3",
            "/usr/local/bin/python3",
            "/Library/Frameworks/Python.framework/Versions/Current/bin/python3",
        ] {
            if Path::new(path).is_file() {
                out.push(path.into());
            }
        }
        out.extend(["python3", "python"].map(String::from));
    }
    out
}

fn python_runs(program: &str, check: &str) -> bool {
    Command::new(program)
        .args(["-c", check])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// The first Python 3 that can load the table's dependencies, else the first Python 3 at all.
fn find_python() -> String {
    let candidates = python_candidates();
    let ready = "import sys, yaml; raise SystemExit(0 if sys.version_info >= (3, 10) else 1)";
    if let Some(found) = candidates
        .iter()
        .find(|program| python_runs(program, ready))
    {
        return found.clone();
    }
    let any = "import sys; raise SystemExit(0 if sys.version_info[0] >= 3 else 1)";
    candidates
        .iter()
        .find(|program| python_runs(program, any))
        .cloned()
        .unwrap_or_else(|| {
            candidates
                .last()
                .cloned()
                .unwrap_or_else(|| "python3".into())
        })
}

fn archive_path() -> PathBuf {
    let path = data_root().join("archive.json");
    let legacy = engine_root().join("archive.json");
    if !path.is_file() && legacy.is_file() {
        let _ = fs::copy(&legacy, &path);
    }
    path
}

pub fn scenarios_dir() -> PathBuf {
    content_root().join("scenarios")
}

pub fn rulesets_dir() -> PathBuf {
    content_root().join("rulesets")
}

pub fn remove_scenario(dir: &Path, file: &str) -> bool {
    let Some(path) = safe_join(dir, file) else {
        return false;
    };
    if !path.is_file() {
        return false;
    }
    fs::remove_file(path).is_ok()
}

pub fn remove_asset(dir: &Path, name: &str) -> bool {
    let Some(path) = safe_join(dir, name) else {
        return false;
    };
    if !path.is_file() {
        return false;
    }
    let sidecar = crate::audio::sidecar(&path);
    let removed = fs::remove_file(&path).is_ok();
    if sidecar.is_file() {
        let _ = fs::remove_file(sidecar);
    }
    removed
}

fn safe_join(dir: &Path, name: &str) -> Option<PathBuf> {
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
        || name.starts_with('.')
    {
        return None;
    }
    Some(dir.join(name))
}

impl Studio {
    pub fn scenario_archived(&self, file: &str) -> bool {
        self.hold.scenarios.contains(file)
    }

    pub fn asset_archived(&self, scenario_file: &str, name: &str) -> bool {
        self.hold.assets.contains(&asset_key(scenario_file, name))
    }

    pub fn book_archived(&self, id: &str) -> bool {
        self.hold.books.contains(id) || self.hold.removed_books.contains(id)
    }

    pub fn show_archived(&mut self) {
        self.archived_view = !self.archived_view;
        self.pending_delete = None;
        self.status.clear();
    }

    pub fn archive_scenario(&mut self, file: &str) {
        if file.is_empty() {
            return;
        }
        let title = self
            .scenarios
            .iter()
            .find(|scene| scene.file == file)
            .map(|scene| scene.title.clone())
            .unwrap_or_else(|| file.to_string());
        if self.hold.scenarios.contains(file) {
            self.hold.scenarios.remove(file);
            self.status = format!("{title} is back on the shelf.");
        } else {
            self.hold.scenarios.insert(file.to_string());
            self.status = format!("{title} is archived.");
        }
        self.pending_delete = None;
        self.hold.save();
    }

    pub fn delete_scenario(&mut self, file: &str) {
        let title = self
            .scenarios
            .iter()
            .find(|scene| scene.file == file)
            .map(|scene| scene.title.clone())
            .unwrap_or_else(|| file.to_string());
        if !self.confirm_delete(&format!("scenario:{file}"), &title) {
            return;
        }
        if !remove_scenario(&scenarios_dir(), file) && !self.scenario_archived(file) {
            self.status = format!("{title} restored.");
            return;
        }
        let id = self
            .scenarios
            .iter()
            .find(|scene| scene.file == file)
            .map(|scene| scene.id.clone());
        self.scenarios.retain(|scene| scene.file != file);
        self.hold.scenarios.remove(file);
        self.hold.save();
        self.stop_preview_owned(file);
        if let Some(id) = id {
            if self.scenario.as_deref() == Some(id.as_str()) {
                self.scenario = self.scenarios.first().map(|scene| scene.id.clone());
                self.selection = crate::model::Selection::None;
            }
            if self.table.scenario.as_deref() == Some(id.as_str()) {
                self.table.scenario = self.scenario.clone();
            }
        }
        self.status = format!("{title} is deleted.");
    }

    pub fn archive_asset(&mut self, scenario_file: &str, name: &str) {
        let key = asset_key(scenario_file, name);
        if self.hold.assets.contains(&key) {
            self.hold.assets.remove(&key);
            self.status = format!("{name} is back in the library.");
        } else {
            self.hold.assets.insert(key);
            self.status = format!("{name} is archived.");
        }
        self.pending_delete = None;
        self.hold.save();
    }

    pub fn delete_asset(&mut self, scenario_file: &str, name: &str, folder: &str) {
        if !self.confirm_delete(&format!("asset:{scenario_file}|{name}"), name) {
            return;
        }
        let dir = crate::audio::beside_kind(scenario_file, folder);
        let removed = dir.as_ref().is_some_and(|dir| {
            remove_asset(dir, name)
                || (folder == "art" && remove_asset(&dir.join("rulesets"), name))
        });
        if !removed {
            self.status = format!("{name} is still in the library.");
            return;
        }
        if self.playing_clip(scenario_file, name) {
            self.stop_loop();
        }
        self.hold.assets.remove(&asset_key(scenario_file, name));
        self.hold.save();
        self.status = format!("{name} is deleted.");
    }

    pub fn archive_book(&mut self, id: &str) {
        let name = self
            .books
            .iter()
            .find(|book| book.id == id)
            .map(|book| book.name.clone())
            .unwrap_or_else(|| id.to_string());
        self.hold.removed_books.remove(id);
        if self.hold.books.contains(id) {
            self.hold.books.remove(id);
            self.status = format!("{name} is back on the shelf.");
        } else {
            self.hold.books.insert(id.to_string());
            self.status = format!("{name} is archived.");
        }
        self.pending_delete = None;
        self.hold.save();
    }

    pub fn delete_book(&mut self, id: &str) {
        let name = self
            .books
            .iter()
            .find(|book| book.id == id)
            .map(|book| book.name.clone())
            .unwrap_or_else(|| id.to_string());
        let runs = self
            .books
            .iter()
            .find(|book| book.id == id)
            .is_some_and(|book| book.runs);
        if !self.confirm_delete(&format!("book:{id}"), &name) {
            return;
        }
        let overlay = rulesets_dir().join(format!("{id}.json"));
        if overlay.is_file() {
            let _ = fs::remove_file(overlay);
        }
        self.hold.books.remove(id);
        if runs {
            self.hold.removed_books.insert(id.to_string());
        } else {
            self.books.retain(|book| book.id != id);
            self.hold.removed_books.insert(id.to_string());
        }
        if self.book.as_deref() == Some(id) {
            self.book = None;
            self.selection = crate::model::Selection::None;
        }
        self.hold.save();
        self.status = if runs {
            format!("{name} is off the shelf. The engine still has its rules.")
        } else {
            format!("{name} is deleted.")
        };
    }

    fn confirm_delete(&mut self, key: &str, title: &str) -> bool {
        if self.pending_delete.as_deref() == Some(key) {
            self.pending_delete = None;
            return true;
        }
        self.pending_delete = Some(key.to_string());
        self.status = format!("Press Delete again to remove {title}.");
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeding_keeps_user_edits_and_refreshes_untouched_catalog_files() {
        let root = std::env::temp_dir().join(format!("studio-seed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (bundle, content) = (root.join("bundle"), root.join("content"));
        fs::create_dir_all(bundle.join("scenarios/one.art")).unwrap();
        fs::create_dir_all(bundle.join("rulesets")).unwrap();
        fs::write(bundle.join("scenarios/one.yaml"), "v1").unwrap();
        fs::write(bundle.join("scenarios/two.yaml"), "v1").unwrap();
        fs::write(bundle.join("scenarios/one.art/cover.png"), "png").unwrap();
        fs::write(bundle.join("scenarios/one.yaml.bak"), "old").unwrap();
        fs::write(bundle.join("rulesets/extra.json"), "{}").unwrap();

        assert_eq!(seed_content_into(&bundle, &content), 4);
        assert!(content.join("scenarios/one.art/cover.png").is_file());
        assert!(!content.join("scenarios/one.yaml.bak").exists());

        fs::write(content.join("scenarios/two.yaml"), "mine").unwrap();
        fs::write(bundle.join("scenarios/one.yaml"), "v2").unwrap();
        fs::write(bundle.join("scenarios/two.yaml"), "v2").unwrap();
        assert_eq!(seed_content_into(&bundle, &content), 1);
        assert_eq!(
            fs::read_to_string(content.join("scenarios/one.yaml")).unwrap(),
            "v2"
        );
        assert_eq!(
            fs::read_to_string(content.join("scenarios/two.yaml")).unwrap(),
            "mine"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn hold_round_trips_and_delete_stays_inside_the_folder() {
        let dir = std::env::temp_dir().join(format!("dm-hold-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let index = dir.join("archive.json");
        let mut hold = Hold::default();
        hold.scenarios.insert("ember_hollow.yaml".into());
        hold.assets
            .insert("nightmare_dicebound.yaml|dock-waves.mp3".into());
        hold.save_to(&index);
        let loaded = Hold::load_from(&index);
        assert!(loaded.scenarios.contains("ember_hollow.yaml"));
        assert!(
            loaded
                .assets
                .contains("nightmare_dicebound.yaml|dock-waves.mp3")
        );

        fs::write(dir.join("note.yaml"), "id: note\n").unwrap();
        fs::write(dir.join("keep.yaml"), "id: keep\n").unwrap();
        assert!(remove_scenario(&dir, "note.yaml"));
        assert!(!dir.join("note.yaml").exists());
        assert!(dir.join("keep.yaml").is_file());
        assert!(!remove_scenario(&dir, "../keep.yaml"));
        assert!(dir.join("keep.yaml").is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
