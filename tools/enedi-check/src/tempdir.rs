//! Directories that stay distinct when tests and checks run in parallel.
//!
//! A timestamp alone is not a name. `create_dir` fails when the path exists,
//! and the next attempt uses a different suffix.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn unique_dir(prefix: &str) -> Result<PathBuf, String> {
    let parent = std::env::temp_dir();
    for attempt in 0..64 {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = parent.join(format!("{prefix}-{}-{nanos}-{attempt}", std::process::id()));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(format!("create {}: {err}", path.display())),
        }
    }
    Err(format!("could not create a unique {prefix} directory"))
}

/// A unique folder that is deleted with the value.
#[cfg(test)]
pub struct TempDir(PathBuf);

#[cfg(test)]
impl TempDir {
    pub fn new(prefix: &str) -> Result<Self, String> {
        unique_dir(prefix).map(Self)
    }

    pub fn path(&self) -> &std::path::Path {
        &self.0
    }
}

#[cfg(test)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
