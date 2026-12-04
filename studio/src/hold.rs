//! What is archived or removed, kept beside the scenario files.
//!
//! Archive hides a thing and leaves its file. Delete removes the file.
//! A built-in ruleset has no file of its own, so deleting it only takes it off the shelf.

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

/// Source tree or packaged Resources folder that holds scenarios, rules, and audio.
pub fn prototype_root() -> PathBuf {
    if let Ok(path) = std::env::var("DM_PROTOTYPE") {
        let path = PathBuf::from(path);
        if path.is_dir() {
            return path;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for path in [
            exe.parent().map(|dir| dir.join("prototype")),
            exe.parent().and_then(|dir| dir.parent()).map(|dir| dir.join("Resources/prototype")),
            exe.parent().and_then(|dir| dir.parent()).map(|dir| dir.join("prototype")),
        ]
        .into_iter()
        .flatten()
        {
            if path.join("scenarios").is_dir() {
                return path;
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype")
}

/// Writable studio data (settings, archive, campaign db). Defaults beside prototype.
pub fn data_root() -> PathBuf {
    if let Ok(path) = std::env::var("DM_DATA") {
        let path = PathBuf::from(path);
        let _ = fs::create_dir_all(&path);
        return path;
    }
    // Packaged binaries keep saves in the user profile. A `cargo run` from
    // the source tree keeps them beside the prototype instead.
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let packaged = std::env::current_exe()
        .ok()
        .is_some_and(|exe| !exe.starts_with(&source))
        && std::env::var_os("DM_PROTOTYPE").is_none();
    if packaged {
        if let Some(dir) = user_data_dir() {
            let _ = fs::create_dir_all(&dir);
            if dir.is_dir() {
                return dir;
            }
        }
    }
    let path = prototype_root().join("data");
    let _ = fs::create_dir_all(&path);
    path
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
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME").map(|home| {
            PathBuf::from(home).join("Library/Application Support/DungeonMaster")
        })
    }
}

/// Python 3 on this machine. Windows installs usually expose `py` or `python`,
/// not `python3`. UTF-8 mode keeps scenario text from being read as the
/// console code page.
pub fn python_command() -> Command {
    let mut command = Command::new(python_program());
    command.env("PYTHONUTF8", "1");
    command.env("PYTHONIOENCODING", "utf-8");
    command
}

fn python_program() -> String {
    static PROGRAM: OnceLock<String> = OnceLock::new();
    PROGRAM
        .get_or_init(|| {
            let candidates: &[&str] = if cfg!(windows) {
                &["py", "python", "python3"]
            } else {
                &["python3", "python"]
            };
            for candidate in candidates {
                let ok = Command::new(candidate)
                    .args(["-c", "import sys; raise SystemExit(0 if sys.version_info[0] >= 3 else 1)"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .is_ok_and(|status| status.success());
                if ok {
                    return (*candidate).to_string();
                }
            }
            candidates[0].to_string()
        })
        .clone()
}

fn archive_path() -> PathBuf {
    let path = data_root().join("archive.json");
    let legacy = prototype_root().join("archive.json");
    if !path.is_file() && legacy.is_file() {
        let _ = fs::copy(&legacy, &path);
    }
    path
}

pub fn scenarios_dir() -> PathBuf {
    prototype_root().join("scenarios")
}

pub fn rulesets_dir() -> PathBuf {
    prototype_root().join("rulesets")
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
        self.hold
            .assets
            .contains(&asset_key(scenario_file, name))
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
    fn hold_round_trips_and_delete_stays_inside_the_folder() {
        let dir = std::env::temp_dir().join(format!("dm-hold-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let index = dir.join("archive.json");
        let mut hold = Hold::default();
        hold.scenarios.insert("ember_hollow.yaml".into());
        hold.assets.insert("nightmare_dicebound.yaml|dock-waves.mp3".into());
        hold.save_to(&index);
        let loaded = Hold::load_from(&index);
        assert!(loaded.scenarios.contains("ember_hollow.yaml"));
        assert!(loaded
            .assets
            .contains("nightmare_dicebound.yaml|dock-waves.mp3"));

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
