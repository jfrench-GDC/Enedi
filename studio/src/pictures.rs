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
