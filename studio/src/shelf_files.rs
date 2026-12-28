//! The files beside a scenario: pictures, loops, papers, and the notes with them.
//!
//! A path means the same file in both builds. The desktop app opens it. A page
//! asks the host that served it, and keeps the host's list so that drawing a
//! shelf asks nothing.

pub const MAX_BYTES: u64 = 24 * 1024 * 1024;

/// A file someone chose, before it is on a shelf.
pub struct Incoming {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl Incoming {
    #[cfg(test)]
    pub fn read(path: &std::path::Path) -> Self {
        Self {
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            bytes: std::fs::read(path).unwrap(),
        }
    }
}

/// Files being read. A page can only read one while it goes on drawing.
pub type Reading = std::sync::mpsc::Receiver<Result<Vec<Incoming>, String>>;

pub fn read_chosen(files: Vec<rune::FileHandle>) -> Reading {
    let (send, receive) = std::sync::mpsc::channel();
    let too_large = files
        .iter()
        .any(|file| file.size().is_some_and(|size| size > MAX_BYTES));
    if too_large {
        let _ = send.send(Err("That file is too large (24 MB max).".into()));
        return receive;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = send.send(
        files
            .iter()
            .map(|file| incoming(file, file.read_bytes()))
            .collect(),
    );
    #[cfg(target_arch = "wasm32")]
    crate::net::spawn(async move {
        let mut read = Vec::new();
        for file in &files {
            read.push(incoming(file, file.read().await));
        }
        let _ = send.send(read.into_iter().collect());
    });
    receive
}

fn incoming(file: &rune::FileHandle, read: std::io::Result<Vec<u8>>) -> Result<Incoming, String> {
    match read {
        Ok(bytes) if bytes.is_empty() => Err("The file was empty.".into()),
        Ok(bytes) => Ok(Incoming {
            name: file.name().to_string(),
            bytes,
        }),
        Err(_) => Err("That file could not be read.".into()),
    }
}

pub use shelf::{copy, is_file, names, player, read_text, remove, write};

#[cfg(not(target_arch = "wasm32"))]
mod shelf {
    use std::fs;
    use std::path::Path;

    pub fn is_file(path: &Path) -> bool {
        path.is_file()
    }

    /// The files in one folder, by name.
    pub fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.path().is_file())
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        names.sort();
        names
    }

    /// The words of a note: loop points or a playlist.
    pub fn read_text(path: &Path) -> Option<String> {
        fs::read_to_string(path).ok()
    }

    pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
        const FAILED: &str = "The file could not be stored.";
        let folder = path.parent().ok_or(FAILED)?;
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(FAILED)?;
        let part = folder.join(format!(".{name}.part"));
        let stored = fs::create_dir_all(folder)
            .and_then(|()| fs::write(&part, bytes))
            .and_then(|()| fs::rename(&part, path));
        stored.map_err(|_| {
            let _ = fs::remove_file(&part);
            FAILED.to_string()
        })
    }

    pub fn copy(from: &Path, to: &Path) -> Result<(), String> {
        let bytes = fs::read(from).map_err(|_| "That file could not be read.".to_string())?;
        write(to, &bytes)
    }

    /// Remove a file and the loop points saved with it.
    pub fn remove(path: &Path) -> Result<(), String> {
        fs::remove_file(path).map_err(|_| "The file could not be removed.".to_string())?;
        if !crate::audio::is_playlist(path) {
            let _ = fs::remove_file(crate::audio::sidecar(path));
        }
        Ok(())
    }

    pub fn player(path: &Path) -> rune::Player {
        rune::Player::audio(path.to_path_buf())
    }
}

#[cfg(target_arch = "wasm32")]
pub use shelf::url;

#[cfg(target_arch = "wasm32")]
mod shelf {
    use serde::Deserialize;
    use serde_json::{Value, json};
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::path::Path;

    /// The host's list. A mark changes when its file does.
    #[derive(Default, Deserialize)]
    struct Index {
        files: BTreeMap<String, String>,
        notes: BTreeMap<String, String>,
    }

    thread_local! {
        static INDEX: RefCell<Option<Index>> = const { RefCell::new(None) };
    }

    /// Someone who may not read the host's library has an empty one.
    fn index<T>(ask: impl FnOnce(&mut Index) -> T) -> T {
        INDEX.with(|held| {
            let mut held = held.borrow_mut();
            ask(held.get_or_insert_with(|| {
                crate::net::table_json("GET", "/api/studio/assets", None).unwrap_or_default()
            }))
        })
    }

    /// The host's name for a path: `quay.art/pier.png`.
    fn key(path: &Path) -> Option<String> {
        let inside = path.strip_prefix(crate::hold::scenarios_dir()).ok()?;
        Some(inside.to_str()?.to_string())
    }

    fn named(path: &Path) -> Result<String, String> {
        key(path).ok_or_else(|| "That file is not in the library.".into())
    }

    pub fn is_file(path: &Path) -> bool {
        key(path).is_some_and(|key| index(|index| index.files.contains_key(&key)))
    }

    pub fn names(dir: &Path) -> Vec<String> {
        let Some(folder) = key(dir).map(|key| format!("{key}/")) else {
            return Vec::new();
        };
        index(|index| {
            index
                .files
                .range(folder.clone()..)
                .map_while(|(path, _)| path.strip_prefix(&folder))
                .filter(|name| !name.contains('/'))
                .map(str::to_string)
                .collect()
        })
    }

    pub fn read_text(path: &Path) -> Option<String> {
        let key = key(path)?;
        index(|index| index.notes.get(&key).cloned())
    }

    pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
        let key = named(path)?;
        let route = format!("/api/studio/asset?path={}", crate::platform::encode(&key));
        let headers = [("Content-Type", "application/octet-stream")];
        let (status, text) = crate::net::fetch_blocking("POST", &route, &headers, Some(bytes))?;
        let reply: Value = serde_json::from_str(&text).unwrap_or_default();
        if status != 200 {
            return Err(reply["error"]
                .as_str()
                .unwrap_or("The host could not store that file.")
                .to_string());
        }
        index(|index| {
            if let Ok(words) = std::str::from_utf8(bytes)
                && key.ends_with(".json")
            {
                index.notes.insert(key.clone(), words.to_string());
            }
            let mark = reply["mark"].as_str().unwrap_or("").to_string();
            index.files.insert(key, mark);
        });
        Ok(())
    }

    pub fn copy(from: &Path, to: &Path) -> Result<(), String> {
        let (from, to) = (named(from)?, named(to)?);
        let body = json!({"from": from, "to": to});
        let reply: Value = crate::net::table_json("POST", "/api/studio/asset-copy", Some(&body))?;
        let mark = reply["mark"].as_str().unwrap_or("").to_string();
        index(|index| index.files.insert(to, mark));
        Ok(())
    }

    pub fn remove(path: &Path) -> Result<(), String> {
        let body = json!({"path": named(path)?});
        let _: Value = crate::net::table_json("POST", "/api/studio/asset-remove", Some(&body))?;
        INDEX.with(|held| *held.borrow_mut() = None);
        Ok(())
    }

    /// Where the page fetches a file. The mark makes a replaced picture a new address.
    pub fn url(path: &Path) -> Option<String> {
        let key = key(path)?;
        let mark = index(|index| index.files.get(&key).cloned())?;
        Some(format!(
            "/api/studio/asset?path={}&v={mark}",
            crate::platform::encode(&key)
        ))
    }

    pub fn player(path: &Path) -> rune::Player {
        rune::Player::request(url(path).unwrap_or_default()).audio()
    }
}
