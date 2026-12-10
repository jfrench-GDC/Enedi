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
    Some(cache().get()?.file(path, 156.0, 2.0).pixels().clone())
}

/// Decode a downloaded picture for a plate `width` points wide; `None` until it is on disk.
pub fn open_at(path: &Path, width: f32) -> Option<Pixels> {
    if !path.is_file() {
        return None;
    }
    Some(cache().get()?.file(path, width, 2.0).pixels().clone())
}

/// Decode scenario cover art stored as `scenario.yaml|image.jpg`.
pub fn open_scenario_art(art: &str) -> Option<Pixels> {
    let art = art.trim();
    if art.is_empty() {
        return None;
    }
    let (file, name) = art.split_once('|')?;
    let path = crate::audio::picture_path(file, name)?;
    open(&path)
}

/// Card or cover art stored as `owner.yaml|image.jpg`, decoded for a plate `width` points wide.
pub fn open_scenario_art_at(art: &str, width: f32) -> Option<Pixels> {
    let (file, name) = art.trim().split_once('|')?;
    open_at(&crate::audio::picture_path(file, name)?, width)
}

/// Cover for a ruleset: chosen `art` first, else the built-in OGA plate.
pub fn open_book_cover(art: &str, book_id: &str) -> Option<Pixels> {
    if !art.trim().is_empty() {
        return open_scenario_art(art);
    }
    open_ruleset_art(book_id)
}

/// OpenGameArt CC0 covers for built-in rulesets (`library.art/rulesets/`).
pub fn open_ruleset_art(book_id: &str) -> Option<Pixels> {
    let name = ruleset_cover_file(book_id)?;
    let path = crate::audio::picture_path(crate::assets::LIBRARY, name)?;
    open(&path)
}

fn ruleset_cover_file(book_id: &str) -> Option<&'static str> {
    Some(match book_id {
        "dicebound" => "dark-woods.png",
        "ember-lite" => "peaks.png",
        "coc7" | "brp" => "mist.jpg",
        "ore" => "wizard-tower.png",
        "fitd" => "swamp.png",
        "gumshoe" => "night.png",
        "osr" => "ruins.png",
        "tiny" => "desert.png",
        "icrpg" => "cold-mountain.png",
        "gurps" => "ranges.png",
        "d20" | "fourth" | "fifth" => "forest-path.png",
        "fate" => "wizard-tower.png",
        "contextbound" => "scifi.jpg",
        "quorum" => "scifi.jpg",
        "storyteller" => "swamp.png",
        "amber" => "desert.png",
        "deathtodice" => "deep.jpg",
        _ => return None,
    })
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
        assert!(crate::audio::picture_path("library.yaml", "../x.jpg").is_none());
        assert!(
            crate::audio::picture_path("library.yaml", "KEYART_Temp_01.jpg").is_some(),
            "library.art must resolve for scenario covers"
        );
    }

    #[test]
    fn ruleset_covers_resolve_from_library_art() {
        assert_eq!(ruleset_cover_file("dicebound"), Some("dark-woods.png"));
        assert_eq!(ruleset_cover_file("unknown-custom"), None);
        let dir = crate::audio::beside_kind(crate::assets::LIBRARY, "art")
            .expect("library.art")
            .join("rulesets");
        for id in ["dicebound", "ember-lite", "coc7", "fate", "quorum"] {
            let name = ruleset_cover_file(id).expect(id);
            assert!(dir.join(name).is_file(), "missing {id} → {name}");
        }
        assert!(
            crate::audio::picture_path("library.yaml", "join-table.png")
                .is_some_and(|p| p.is_file()),
            "custom art path must resolve"
        );
        assert!(
            ruleset_cover_file("dicebound").is_some(),
            "empty art falls back to built-in plate"
        );
        // Scenario-specific covers are optional; library join art must resolve.
        assert!(
            crate::audio::picture_path("library.yaml", "join-table.png")
                .is_some_and(|p| p.is_file()),
            "missing library.yaml|join-table.png"
        );
        assert!(
            crate::audio::picture_path("nightmare_dicebound.yaml", "charles.jpg")
                .is_some_and(|p| p.is_file()),
            "missing nightmare portrait"
        );
    }
}
