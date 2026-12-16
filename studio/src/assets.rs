//! Files already stored beside a scenario.
//!
//! The Bell's Red Requiem keeps loops in `nightmare_dicebound.audio` and faces
//! in `nightmare_dicebound.portraits`. The library reads those folders.

use crate::audio;
use crate::model::{AssetKind, Scenario};

pub struct Filed {
    pub scenario: String,
    /// Scenario filename, so the card can open that scenario's audio folder.
    pub file: String,
    pub name: String,
    pub sfx: bool,
    pub music: bool,
    pub amb: bool,
    pub portrait: bool,
    pub art: bool,
    pub location: bool,
    pub icon: bool,
    pub doc: bool,
    /// A playlist of takes. `name` is the `.playlist.json` file.
    pub playlist: bool,
    pub takes: Vec<String>,
}

/// Files added from the library, not borrowed from a scenario.
pub const LIBRARY: &str = "library.yaml";

const IMAGES: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];

pub fn on_machine(scenarios: &[Scenario]) -> Vec<Filed> {
    let mut filed = Vec::new();
    for scene in scenarios {
        if scene.file.is_empty() {
            continue;
        }
        if let Some(dir) = audio::folder(&scene.file) {
            for name in audio::list(&dir) {
                let (sfx, music, amb) = sound_roles(scene, &name);
                filed.push(Filed {
                    scenario: scene.title.clone(),
                    file: scene.file.clone(),
                    name,
                    sfx,
                    music,
                    amb,
                    portrait: false,
                    art: false,
                    location: false,
                    icon: false,
                    doc: false,
                    playlist: false,
                    takes: Vec::new(),
                });
            }
        }
        if let Some(dir) = audio::portraits(&scene.file) {
            for name in images(&dir) {
                filed.push(Filed {
                    scenario: scene.title.clone(),
                    file: scene.file.clone(),
                    name,
                    sfx: false,
                    music: false,
                    amb: false,
                    portrait: true,
                    art: false,
                    location: false,
                    icon: false,
                    doc: false,
                    playlist: false,
                    takes: Vec::new(),
                });
            }
        }
        if let Some(dir) = audio::beside_kind(&scene.file, "art") {
            for name in images(&dir) {
                filed.push(Filed {
                    scenario: scene.title.clone(),
                    file: scene.file.clone(),
                    name,
                    sfx: false,
                    music: false,
                    amb: false,
                    portrait: false,
                    art: true,
                    location: false,
                    icon: false,
                    doc: false,
                    playlist: false,
                    takes: Vec::new(),
                });
            }
        }
        if let Some(dir) = audio::beside_kind(&scene.file, "locations") {
            for name in images(&dir) {
                filed.push(Filed {
                    scenario: scene.title.clone(),
                    file: scene.file.clone(),
                    name,
                    sfx: false,
                    music: false,
                    amb: false,
                    portrait: false,
                    art: false,
                    location: true,
                    icon: false,
                    doc: false,
                    playlist: false,
                    takes: Vec::new(),
                });
            }
        }
        if let Some(dir) = audio::beside_kind(&scene.file, "icons") {
            for name in images(&dir) {
                filed.push(Filed {
                    scenario: scene.title.clone(),
                    file: scene.file.clone(),
                    name,
                    sfx: false,
                    music: false,
                    amb: false,
                    portrait: false,
                    art: false,
                    location: false,
                    icon: true,
                    doc: false,
                    playlist: false,
                    takes: Vec::new(),
                });
            }
        }
        if let Some(dir) = audio::beside_kind(&scene.file, "docs") {
            for name in audio::list_ext(
                &dir,
                &["pdf", "txt", "md", "html", "png", "jpg", "jpeg", "webp"],
            ) {
                filed.push(Filed {
                    scenario: scene.title.clone(),
                    file: scene.file.clone(),
                    name,
                    sfx: false,
                    music: false,
                    amb: false,
                    portrait: false,
                    art: false,
                    location: false,
                    icon: false,
                    doc: true,
                    playlist: false,
                    takes: Vec::new(),
                });
            }
        }
    }
    filed.extend(library_files());
    absorb_playlists(filed)
}

fn library_files() -> Vec<Filed> {
    let mut filed = Vec::new();
    if let Some(dir) = audio::folder(LIBRARY) {
        for name in audio::list(&dir) {
            let span = audio::read_span(&dir.join(&name));
            let (sfx, music, amb) = match span.role {
                audio::SoundRole::Sfx => (true, false, false),
                audio::SoundRole::Music => (false, true, false),
                audio::SoundRole::Amb | audio::SoundRole::Inferred => (false, false, true),
            };
            filed.push(blank("Library", LIBRARY, name, sfx, music, amb));
        }
    }
    if let Some(dir) = audio::beside_kind(LIBRARY, "portraits") {
        for name in images(&dir) {
            let mut row = blank("Library", LIBRARY, name, false, false, false);
            row.portrait = true;
            filed.push(row);
        }
    }
    if let Some(dir) = audio::beside_kind(LIBRARY, "art") {
        for name in images(&dir) {
            let mut row = blank("Library", LIBRARY, name, false, false, false);
            row.art = true;
            filed.push(row);
        }
        // Built-in ruleset covers live one folder down so they stay grouped on disk.
        for name in images(&dir.join("rulesets")) {
            let mut row = blank("Rule Sets", LIBRARY, name, false, false, false);
            row.art = true;
            filed.push(row);
        }
    }
    if let Some(dir) = audio::beside_kind(LIBRARY, "locations") {
        for name in images(&dir) {
            let mut row = blank("Library", LIBRARY, name, false, false, false);
            row.location = true;
            filed.push(row);
        }
    }
    if let Some(dir) = audio::beside_kind(LIBRARY, "icons") {
        for name in images(&dir) {
            let mut row = blank("Library", LIBRARY, name, false, false, false);
            row.icon = true;
            filed.push(row);
        }
    }
    if let Some(dir) = audio::beside_kind(LIBRARY, "docs") {
        for name in audio::list_ext(
            &dir,
            &["pdf", "txt", "md", "html", "png", "jpg", "jpeg", "webp"],
        ) {
            let mut row = blank("Library", LIBRARY, name, false, false, false);
            row.doc = true;
            filed.push(row);
        }
    }
    filed
}

fn blank(scenario: &str, file: &str, name: String, sfx: bool, music: bool, amb: bool) -> Filed {
    Filed {
        scenario: scenario.into(),
        file: file.into(),
        name,
        sfx,
        music,
        amb,
        portrait: false,
        art: false,
        location: false,
        icon: false,
        doc: false,
        playlist: false,
        takes: Vec::new(),
    }
}

fn absorb_playlists(mut filed: Vec<Filed>) -> Vec<Filed> {
    let mut owners: Vec<String> = filed.iter().map(|file| file.file.clone()).collect();
    if !owners.iter().any(|file| file == LIBRARY) {
        owners.push(LIBRARY.into());
    }
    owners.sort();
    owners.dedup();
    for owner in owners {
        let Some(dir) = audio::folder(&owner) else {
            continue;
        };
        let lists = audio::playlists(&dir);
        if lists.is_empty() {
            continue;
        }
        let members: std::collections::HashSet<String> = lists
            .iter()
            .flat_map(|list| list.takes.iter().cloned())
            .collect();
        let title = filed
            .iter()
            .find(|file| file.file == owner)
            .map(|file| file.scenario.clone())
            .unwrap_or_else(|| {
                if owner == LIBRARY {
                    "Library".into()
                } else {
                    owner.clone()
                }
            });
        filed.retain(|file| file.file != owner || !members.contains(&file.name));
        for list in lists {
            let (sfx, music, amb) = match list.span.role {
                audio::SoundRole::Sfx => (true, false, false),
                audio::SoundRole::Music => (false, true, false),
                audio::SoundRole::Amb => (false, false, true),
                audio::SoundRole::Inferred => {
                    if list
                        .takes
                        .iter()
                        .any(|take| take.starts_with("sfx-") || take.starts_with("footsteps-"))
                    {
                        (true, false, false)
                    } else {
                        (false, false, true)
                    }
                }
            };
            let mut row = blank(&title, &owner, list.file, sfx, music, amb);
            row.playlist = true;
            row.takes = list.takes;
            filed.push(row);
        }
    }
    filed
}

pub fn shows(shelf: AssetKind, file: &Filed) -> bool {
    match shelf {
        AssetKind::Shelf => true,
        AssetKind::Sfx => file.sfx,
        AssetKind::Music => file.music,
        AssetKind::Amb => file.amb,
        AssetKind::Art => file.art || file.portrait,
        AssetKind::Portraits => file.portrait,
        AssetKind::Locations => file.location,
        AssetKind::Icons => file.icon,
        AssetKind::Docs => file.doc,
    }
}

/// Sound files (clips and playlists), not pictures or docs.
pub fn is_sound(file: &Filed) -> bool {
    !file.portrait && !file.art && !file.location && !file.icon && !file.doc
}

/// Shop filters that browse audio packs instead of picture covers.
pub fn shop_audio_filter(kind: AssetKind) -> bool {
    matches!(
        kind,
        AssetKind::Shelf | AssetKind::Sfx | AssetKind::Music | AssetKind::Amb
    )
}

fn sound_roles(scene: &Scenario, name: &str) -> (bool, bool, bool) {
    let mut sfx = name.starts_with("sfx-") || name.starts_with("footsteps-");
    let mut music = false;
    let mut amb = false;
    for place in &scene.places {
        if place.ambience == name {
            amb = true;
        }
        if place.music == name {
            music = true;
        }
        if place.layers.iter().any(|layer| layer.file == name) {
            amb = true;
        }
        for feature in &place.features {
            if feature.fail_sound.file == name
                || feature.partial_sound.file == name
                || feature.open_sound.file == name
            {
                sfx = true;
            }
        }
    }
    for item in &scene.items {
        if item.read_sound.file == name || item.take_sound.file == name {
            sfx = true;
        }
    }
    for person in &scene.people {
        if person.sounds.iter().any(|(_, sound)| sound.file == name) {
            sfx = true;
        }
    }
    if !sfx && !music && !amb {
        amb = true;
    }
    (sfx, music, amb)
}

fn images(dir: &std::path::Path) -> Vec<String> {
    let mut names = std::fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_string();
            let ext = std::path::Path::new(&name)
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if entry.path().is_file() && IMAGES.contains(&ext.as_str()) {
                Some(name)
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dicebound_files_are_on_the_shelf() {
        let scenes = crate::catalog::scenarios();
        let filed = on_machine(&scenes);
        assert!(
            filed
                .iter()
                .any(|file| file.name == "dock-waves.mp3" && file.amb && !file.music),
            "place beds are amb"
        );
        assert!(
            filed
                .iter()
                .any(|file| file.name == "dock-drone.mp3" && file.music && !file.amb)
        );
        assert!(
            filed
                .iter()
                .any(|file| { file.name == "warehouse-drone.mp3" && file.music && file.amb }),
            "a loop used as both stays on both shelves"
        );
        assert!(
            filed
                .iter()
                .any(|file| file.name == "sfx-barrel-open.mp3" && file.sfx)
        );
        assert!(
            filed
                .iter()
                .any(|file| file.name == "footsteps-wood.mp3" && file.sfx)
        );
        assert!(
            filed
                .iter()
                .any(|file| file.name == "charles.jpg" && file.portrait)
        );
        assert!(
            filed
                .iter()
                .any(|file| file.name == "KEYART_Temp_01.jpg" && file.art && file.file == LIBRARY),
            "library.art imports must appear as art for the scenario cover picker"
        );
        assert!(
            filed.iter().any(|file| {
                file.name == "dicebound.png"
                    && file.art
                    && file.file == LIBRARY
                    && file.scenario == "Rule Sets"
            }),
            "built-in ruleset covers under library.art/rulesets must appear in Assets"
        );
    }

    #[test]
    fn picture_path_finds_library_art_and_portraits() {
        let art =
            crate::audio::picture_path(LIBRARY, "KEYART_Temp_01.jpg").expect("library.art image");
        assert!(art.is_file());
        assert!(art.to_string_lossy().contains("library.art"));
        let ruleset = crate::audio::picture_path(LIBRARY, "dicebound.png")
            .expect("library.art/rulesets image");
        assert!(ruleset.is_file());
        assert!(ruleset.to_string_lossy().contains("rulesets"));
        let face = crate::audio::picture_path("nightmare_dicebound.yaml", "charles.jpg")
            .expect("scenario portrait");
        assert!(face.is_file());
        assert!(face.to_string_lossy().contains(".portraits"));
    }

    #[test]
    fn catalog_loads_persisted_scenario_art() {
        let root = crate::hold::scenarios_dir();
        let path = root.join("_art_persist_probe.yaml");
        let body = r#"
id: art-persist-probe
title: Art Persist Probe
ruleset: ember-lite
starting_location: square
art: library.yaml|KEYART_Temp_01.jpg
locations:
  - id: square
    name: Square
    description: A square.
"#;
        std::fs::write(&path, body).expect("write probe");
        let loaded = crate::catalog::read_scenario(&path);
        let _ = std::fs::remove_file(&path);
        let scene = loaded.expect("probe scenario");
        assert_eq!(scene.art, "library.yaml|KEYART_Temp_01.jpg");
    }
}
