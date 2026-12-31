//! The quality commands: the acceptance register, its evidence, contrast, screenshot
//! comparison, the named bundles, and the milestone gate.

pub mod bundles;
pub mod contrast;
pub mod evidence;
pub mod gate;
pub mod register;
pub mod review_note;
pub mod visual_diff;

use std::env;
use std::path::PathBuf;

/// The interpreter for the tests that are still written in Python.
pub fn python() -> String {
    for name in ["ENEDI_PYTHON", "DM_PYTHON"] {
        if let Ok(value) = env::var(name) {
            if !value.is_empty() {
                return value;
            }
        }
    }
    ["python", "python3"]
        .into_iter()
        .find_map(on_path)
        .map_or_else(|| "python3".to_string(), |path| path.display().to_string())
}

/// A program on PATH, with its folder.
fn on_path(name: &str) -> Option<PathBuf> {
    let file = format!("{name}{}", env::consts::EXE_SUFFIX);
    env::split_paths(&env::var_os("PATH")?)
        .map(|folder| folder.join(&file))
        .find(|path| path.is_file())
}

/// npx is a script on Windows, which only its full name starts.
pub fn npx() -> &'static str {
    if cfg!(windows) {
        "npx.cmd"
    } else {
        "npx"
    }
}
