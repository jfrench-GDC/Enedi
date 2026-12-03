//! Portrait files, decoded once and drawn on the art cards.
//!
//! The cache is built in app setup. A card painted before that stays a plain plate.

use std::path::Path;
use std::sync::OnceLock;

use rune::{ImageCache, Pixels, Waker};

fn cache() -> &'static OnceLock<ImageCache> {
    static CACHE: OnceLock<ImageCache> = OnceLock::new();
    &CACHE
}

pub fn set_waker(wake: Waker) {
    let _ = cache().set(ImageCache::new(wake));
}

pub fn open(path: &Path) -> Option<Pixels> {
    Some(cache().get()?.file(path, 260.0, 2.0).pixels().clone())
}

/// Decode scenario cover art stored as `scenario.yaml|image.jpg`.
pub fn open_scenario_art(art: &str) -> Option<Pixels> {
    let art = art.trim();
    if art.is_empty() {
        return None;
    }
    let (file, name) = art.split_once('|')?;
    if file.is_empty()
        || name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains('|')
    {
        return None;
    }
    let path = crate::audio::portraits(file)?.join(name);
    if !path.is_file() {
        return None;
    }
    open(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenario_art_rejects_path_traversal_and_empty() {
        assert!(open_scenario_art("").is_none());
        assert!(open_scenario_art("only-name.jpg").is_none());
        assert!(open_scenario_art("scene.yaml|../secret.png").is_none());
        assert!(open_scenario_art("scene.yaml|nested/secret.png").is_none());
    }
}
