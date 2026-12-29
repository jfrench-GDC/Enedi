//! Package and cover bytes, kept out of the state that every request copies.
//!
//! What one request writes stays in memory until the host has saved the state
//! that names it. Then it goes to the bucket, or to a folder beside the state
//! file when there is no bucket or the bucket refuses it.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

use super::objects::ObjectStore;
use super::sign::{b64url_decode, b64url_encode};

#[derive(Debug)]
pub struct Blobs {
    folder: PathBuf,
    bucket: Option<ObjectStore>,
    written: RefCell<BTreeMap<String, Vec<u8>>>,
}

impl Blobs {
    pub fn beside(state_path: &str, bucket: Option<ObjectStore>) -> Self {
        Self {
            folder: PathBuf::from(format!("{state_path}.objects")),
            bucket,
            written: RefCell::default(),
        }
    }

    /// A key holds slashes, so the file is named by the key in base64url.
    fn file(&self, key: &str) -> PathBuf {
        self.folder.join(b64url_encode(key.as_bytes()))
    }

    pub fn put(&self, key: &str, bytes: Vec<u8>) {
        self.written.borrow_mut().insert(key.to_string(), bytes);
    }

    pub fn get(&self, key: &str) -> Option<Vec<u8>> {
        if let Some(bytes) = self.written.borrow().get(key) {
            return Some(bytes.clone());
        }
        std::fs::read(self.file(key))
            .ok()
            .or_else(|| self.bucket.as_ref()?.get(key).ok())
    }

    /// The bucket has these bytes, so a link to it works.
    pub fn in_bucket(&self, key: &str) -> bool {
        self.bucket.is_some() && !self.file(key).exists()
    }

    /// Store what this request wrote, and send on what the bucket refused before.
    pub fn flush(&self) -> std::io::Result<()> {
        for (key, bytes) in self.written.take() {
            let file = self.file(&key);
            if self.send(&key, &bytes) {
                let _ = std::fs::remove_file(file);
                continue;
            }
            std::fs::create_dir_all(&self.folder)?;
            let part = file.with_extension("part");
            std::fs::write(&part, bytes)?;
            std::fs::rename(part, file)?;
        }
        if self.bucket.is_some() {
            self.send_waiting();
        }
        Ok(())
    }

    fn send(&self, key: &str, bytes: &[u8]) -> bool {
        self.bucket
            .as_ref()
            .is_some_and(|bucket| bucket.put(key, bytes, content_type(key)).is_ok())
    }

    fn send_waiting(&self) {
        let Ok(files) = std::fs::read_dir(&self.folder) else {
            return;
        };
        for file in files.flatten() {
            let key = file
                .file_name()
                .to_str()
                .and_then(b64url_decode)
                .and_then(|name| String::from_utf8(name).ok());
            let Some((key, bytes)) = key.zip(std::fs::read(file.path()).ok()) else {
                continue;
            };
            if !self.send(&key, &bytes) {
                return;
            }
            let _ = std::fs::remove_file(file.path());
        }
    }
}

pub fn content_type(key: &str) -> &'static str {
    if key.ends_with(".png") {
        "image/png"
    } else if key.ends_with(".jpg") || key.ends_with(".jpeg") {
        "image/jpeg"
    } else {
        "application/zip"
    }
}
