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
    decode(path, 156.0)
}

/// Decode a downloaded picture for a plate `width` points wide; `None` until it is on disk.
pub fn open_at(path: &Path, width: f32) -> Option<Pixels> {
    if !crate::net::IN_BROWSER && !path.is_file() {
        return None;
    }
    decode(path, width)
}

#[cfg(not(target_arch = "wasm32"))]
fn decode(path: &Path, width: f32) -> Option<Pixels> {
    Some(
        cache()
            .get()?
            .file(source(path)?, width, 2.0)
            .pixels()
            .clone(),
    )
}

/// The browser can't see whether the host has a picture until it answers, so a
/// plate keeps its placeholder until the picture decodes. Handles stay held so
/// the cache doesn't drop a fetch between frames and start it again.
#[cfg(target_arch = "wasm32")]
fn decode(path: &Path, width: f32) -> Option<Pixels> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    thread_local! {
        static HELD: RefCell<HashMap<(std::path::PathBuf, u32), rune::image::Image>> = RefCell::new(HashMap::new());
    }
    let url = source(path)?;
    let cache = cache().get()?;
    HELD.with(|held| {
        let mut held = held.borrow_mut();
        let image = held
            .entry((url.clone(), width.to_bits()))
            .or_insert_with(|| cache.file(&url, width, 2.0));
        (image.is_ready() && image.error().is_none()).then(|| image.pixels().clone())
    })
}

/// What the image cache reads: the file itself, or in the browser (where the cache
/// fetches page-relative URLs) the host's copy beside its scenarios.
#[cfg(not(target_arch = "wasm32"))]
fn source(path: &Path) -> Option<std::path::PathBuf> {
    Some(path.to_path_buf())
}

#[cfg(target_arch = "wasm32")]
fn source(path: &Path) -> Option<std::path::PathBuf> {
    let text = path.to_str()?;
    if text.starts_with(REMOTE) {
        return Some(path.to_path_buf());
    }
    let inside = path
        .strip_prefix(crate::hold::scenarios_dir())
        .ok()?
        .to_str()?;
    Some(format!("{REMOTE}?path={}", crate::platform::encode(inside)).into())
}

#[cfg(target_arch = "wasm32")]
const REMOTE: &str = "/api/studio/picture";

/// `owner.yaml|name.jpg` art on disk, or the host's copy in the browser.
fn art(owner: &str, name: &str) -> Option<std::path::PathBuf> {
    #[cfg(target_arch = "wasm32")]
    {
        if owner.is_empty() || name.is_empty() || name.contains(['/', '\\', '|']) {
            return None;
        }
        Some(
            format!(
                "{REMOTE}?owner={}&name={}",
                crate::platform::encode(owner),
                crate::platform::encode(name)
            )
            .into(),
        )
    }
    #[cfg(not(target_arch = "wasm32"))]
    crate::audio::picture_path(owner, name)
}

/// Decode scenario cover art stored as `scenario.yaml|image.jpg`.
pub fn open_scenario_art(art: &str) -> Option<Pixels> {
    let art = art.trim();
    if art.is_empty() {
        return None;
    }
    let (file, name) = art.split_once('|')?;
    open(&self::art(file, name)?)
}

/// Card or cover art stored as `owner.yaml|image.jpg`, decoded for a plate `width` points wide.
pub fn open_scenario_art_at(art: &str, width: f32) -> Option<Pixels> {
    let (file, name) = art.trim().split_once('|')?;
    open_at(&self::art(file, name)?, width)
}

/// Cover for a ruleset: chosen `art` first, else the built-in plate.
pub fn open_book_cover(art: &str, book_id: &str) -> Option<Pixels> {
    if !art.trim().is_empty() {
        return open_scenario_art(art);
    }
    open_ruleset_art(book_id)
}

/// Built-in ruleset covers (`library.art/rulesets/`). One plate per book.
pub fn open_ruleset_art(book_id: &str) -> Option<Pixels> {
    let name = ruleset_cover_file(book_id)?;
    open(&art(crate::assets::LIBRARY, name)?)
}

fn ruleset_cover_file(book_id: &str) -> Option<&'static str> {
    Some(match book_id {
        "fourth" => "4th-edition-line.png",
        "fifth" => "5th-edition.png",
        "amber" => "amber-diceless.png",
        "brp" => "basic-roleplaying.png",
        "coc7" => "call-of-cthulhu.png",
        "contextbound" => "contextbound.png",
        "d20" => "d20-system.png",
        "dicebound" => "dicebound.png",
        "ember-lite" => "ember-lite.png",
        "fate" => "fate.png",
        "fitd" => "forged-in-the-dark.png",
        "gumshoe" => "gumshoe.png",
        "gurps" => "gurps.png",
        "icrpg" => "index-card-rpg.png",
        "lantern-struggle" => "lantern-struggle.png",
        "osr" => "old-school.png",
        "ore" => "one-roll-engine.png",
        "quorum" => "quorum.png",
        "relay-compact" => "relay-compact.png",
        "storyteller" => "storyteller.png",
        "tiny" => "tinyd6.png",
        "vampire-masquerade" => "vampire-the-masquerade.png",
        "world-of-darkness" => "world-of-darkness.png",
        "year-zero" => "year-zero.png",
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
        assert_eq!(ruleset_cover_file("dicebound"), Some("dicebound.png"));
        assert_eq!(ruleset_cover_file("coc7"), Some("call-of-cthulhu.png"));
        assert_eq!(ruleset_cover_file("fourth"), Some("4th-edition-line.png"));
        assert_eq!(ruleset_cover_file("unknown-custom"), None);
        let dir = crate::audio::beside_kind(crate::assets::LIBRARY, "art")
            .expect("library.art")
            .join("rulesets");
        for id in [
            "dicebound",
            "ember-lite",
            "coc7",
            "brp",
            "fate",
            "quorum",
            "fourth",
            "fifth",
            "d20",
            "ore",
            "fitd",
            "gumshoe",
            "osr",
            "tiny",
            "icrpg",
            "gurps",
            "contextbound",
            "storyteller",
            "amber",
            "lantern-struggle",
            "relay-compact",
            "vampire-masquerade",
            "world-of-darkness",
            "year-zero",
            "deathtodice",
        ] {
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
