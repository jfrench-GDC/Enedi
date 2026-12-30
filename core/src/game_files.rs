//! Where a table's built-in games are saved, and where its content is.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::store::Store;

/// Where a program that is not the host keeps the engine and its
/// content. An environment variable still wins.
pub struct Home {
    pub engine: PathBuf,
    pub content: PathBuf,
}

static HOME: OnceLock<Home> = OnceLock::new();

/// Say where they are, once, before the first call that needs them.
pub fn set_home(home: impl FnOnce() -> Home) {
    HOME.get_or_init(home);
}

pub(crate) fn absolute(path: &str) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path))
}

/// The file beside a table's own that holds its built-in games.
pub fn catalog_database(database: &str) -> String {
    format!("{database}.catalog.sqlite")
}

/// Tables saved before the native host kept catalogue play in the main file.
/// They go on from a copy, and the main file keeps its own.
pub(crate) fn adopt_saved_tables(database: &str, catalog_db: &str) -> Result<(), String> {
    if Path::new(catalog_db).exists() || !Path::new(database).is_file() {
        return Ok(());
    }
    let failed = |err: String| format!("the saved tables could not be copied: {err}");
    let store = Store::open(database).map_err(failed)?;
    let saved: i64 = store
        .connection()
        .query_row("SELECT COUNT(*) FROM campaigns", [], |row| row.get(0))
        .map_err(|err| failed(err.to_string()))?;
    if saved == 0 {
        return Ok(());
    }
    // The copy gets its name only when it is whole.
    let part = format!("{catalog_db}.part");
    let _ = std::fs::remove_file(&part);
    store
        .connection()
        .execute("VACUUM INTO ?1", [&part])
        .map_err(|err| failed(err.to_string()))?;
    let copy = Store::open(&part).map_err(failed)?;
    // Seats and invites belong to the host.
    copy.connection()
        .execute("DELETE FROM session_host", [])
        .map_err(|err| failed(err.to_string()))?;
    copy.close().map_err(|err| failed(err.1))?;
    std::fs::rename(&part, catalog_db).map_err(|err| failed(err.to_string()))
}

/// The folder whose scenarios and rulesets this table plays.
pub(crate) fn content_dir() -> PathBuf {
    let named = ["ENEDI_TABLE_CONTENT", "DM_CONTENT"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|path| !path.is_empty()));
    match (named, HOME.get()) {
        (Some(path), _) => PathBuf::from(path),
        (None, Some(home)) => home.content.clone(),
        (None, None) => engine_dir(),
    }
}

pub(crate) fn engine_dir() -> PathBuf {
    if let Ok(path) = std::env::var("DM_ENGINE_DIR") {
        let path = PathBuf::from(path);
        if path.is_dir() {
            return path;
        }
    }
    if let Some(home) = HOME.get() {
        return home.engine.clone();
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for rel in ["engine", "../engine", "../../engine", "../../../engine"] {
                let candidate = dir.join(rel);
                if candidate.join("scenarios").is_dir() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from("engine")
}
