//! Take a scenario out of the library as a file, and bring one in.
//!
//! The core reads and writes the document. This module chooses where it goes:
//! the Downloads folder on the desktop, the browser's own download in a page.

use crate::model::{Scenario, Studio};

/// Whether a typed or chosen path is one scenario file, not a pack.
pub fn is_scenario_file(path: &str) -> bool {
    let path = path.trim().to_ascii_lowercase();
    !path.contains("://")
        && [".yaml", ".yml", ".json"]
            .iter()
            .any(|ending| path.ends_with(ending))
}

impl Studio {
    /// Write the saved scenario as `yaml` or `json`.
    pub fn export_scenario(&mut self, encoding: &str) {
        let Some(scene) = self.open_scenario().cloned() else {
            self.status = "Open a scenario first.".into();
            return;
        };
        if self.dirty {
            self.status = "Save this draft first. An export holds the saved scenario.".into();
            return;
        }
        self.status = match write_out(&scene, encoding) {
            Ok(place) => format!("{} exported to {place}", scene.title),
            Err(error) => format!("Could not export. {error}"),
        };
    }

    /// Add one scenario file to the library and open it.
    pub fn import_scenario_file(&mut self, path: &str) {
        let made = match bring_in(path) {
            Ok(made) => made,
            Err(error) => {
                self.status = format!("Could not import. {error}");
                return;
            }
        };
        let file = made["file"].as_str().unwrap_or("").to_string();
        let Some(scene) = crate::catalog::read_scenario(&crate::hold::scenarios_dir().join(&file))
        else {
            self.status = format!("Could not open {file} after importing it.");
            return;
        };
        let (id, title) = (scene.id.clone(), scene.title.clone());
        self.scenarios.push(scene);
        self.open_scenario_board(&id);
        self.dirty = false;
        let missing: Vec<&str> = made["missing"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|name| name.as_str())
            .collect();
        self.status = if missing.is_empty() {
            format!("{title} imported.")
        } else {
            format!(
                "{title} imported without these files: {}. Add them under Assets.",
                missing.join(", ")
            )
        };
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn write_out(scene: &Scenario, encoding: &str) -> Result<String, String> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .ok_or("No home folder.")?;
    enedi_core::scenario_file::export(
        &crate::hold::scenarios_dir(),
        &scene.file,
        encoding,
        &std::path::Path::new(&home).join("Downloads"),
    )
    .map(|path| path.display().to_string())
}

/// A page can save one file, so its pictures and sounds stay with the host.
#[cfg(target_arch = "wasm32")]
fn write_out(scene: &Scenario, encoding: &str) -> Result<String, String> {
    let file = crate::catalog::saved_source(&scene.file)?;
    let text = enedi_core::scenario_file::exported(&file, encoding)?;
    let stem = scene
        .file
        .trim_end_matches(".yaml")
        .trim_end_matches(".yml");
    let name = format!("{stem}.{encoding}");
    crate::net::download(&name, &text)?;
    Ok(format!(
        "{name} in your downloads. Its pictures and sounds stay on the host's computer."
    ))
}

#[cfg(not(target_arch = "wasm32"))]
fn bring_in(path: &str) -> Result<serde_json::Value, String> {
    enedi_core::scenario_file::import(
        &crate::hold::scenarios_dir(),
        &serde_json::json!({ "path": path }),
    )
}

/// The path is on the host's computer, as it is for a pack.
#[cfg(target_arch = "wasm32")]
fn bring_in(path: &str) -> Result<serde_json::Value, String> {
    crate::net::table_json(
        "POST",
        "/api/studio/scenario-import",
        Some(&serde_json::json!({ "path": path })),
    )
}

#[cfg(test)]
mod tests {
    use super::is_scenario_file;

    #[test]
    fn a_scenario_file_is_not_taken_for_a_pack() {
        for path in ["/tmp/quay.yaml", " ~/Quay.YML ", "C:\\quay.json"] {
            assert!(is_scenario_file(path), "{path}");
        }
        for path in ["/tmp/pack", "/tmp/book.pdf", "https://drive.example/a.json"] {
            assert!(!is_scenario_file(path), "{path}");
        }
    }
}
