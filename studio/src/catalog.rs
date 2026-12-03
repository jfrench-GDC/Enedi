//! The scenario files in `prototype/scenarios` and the rules books the editor already has.
//!
//! A file with no places or no starting place stays off the shelf, the same way the library page skips it.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde::Deserialize;
use serde_yaml::Value;

use crate::model::{
    Book, Check, ClockBeat, Door, Fact, Family, Feature, Item, KernelCatalog, KernelPreview,
    KernelSpec, Layer, Person, Place, Prose, Scenario, Sheet, SheetField, Sound, Threat,
};

#[derive(Deserialize)]
struct RulesFile {
    families: Vec<Family>,
    books: Vec<Book>,
    #[serde(default)]
    kernel_catalog: KernelCatalog,
}

pub fn scenarios() -> Vec<Scenario> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype/scenarios");
    let entries =
        fs::read_dir(&root).unwrap_or_else(|err| panic!("read {}: {err}", root.display()));
    let mut files: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext == "yaml" || ext == "yml")
        })
        .collect();
    files.sort();
    let mut scenarios: Vec<Scenario> = files.iter().filter_map(|path| read_scenario(path)).collect();
    scenarios.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    scenarios
}

pub fn rules() -> (Vec<Family>, Vec<Book>, KernelCatalog) {
    let file: RulesFile = studio_catalog(None::<(&str, &Book)>).unwrap_or_else(|_| {
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/rules.json")))
            .expect("rules catalog")
    });
    (file.families, file.books, file.kernel_catalog)
}

pub fn save_rules(book: &Book) -> Result<Book, String> {
    studio_catalog(Some(("--save", book)))
}

pub fn reset_rules(book: &Book) -> Result<Book, String> {
    studio_catalog(Some(("--reset", book)))
}

pub fn check_kernel(spec: &KernelSpec) -> Result<KernelSpec, String> {
    studio_catalog(Some(("--check-kernels", &serde_json::json!({ "kernels": spec }))))
}

pub fn preview_kernel(spec: &KernelSpec, action: &str, face: i64) -> Result<KernelPreview, String> {
    studio_catalog(Some(("--preview-kernels", &serde_json::json!({
        "kernels": spec, "action": action, "face": face,
    }))))
}

pub fn save_kernel(working: &Book, spec: &KernelSpec) -> Result<Book, String> {
    save_kernel_with(working, spec, studio_command)
}

fn save_kernel_with(
    working: &Book, spec: &KernelSpec, command: impl Fn() -> Command,
) -> Result<Book, String> {
    let mut book = if working.revision.is_empty() {
        working.clone()
    } else {
        // Use the published document so Engine Save doesn't publish open
        // Screen/Book drafts. --save checks the revision again under its lock.
        let current: RulesFile = studio_catalog_with(command(), None::<(&str, &Book)>)?;
        current.books.into_iter()
            .find(|book| book.id == working.id && book.revision == working.revision)
            .ok_or("This ruleset changed on disk. Reopen Studio to load the latest version.")?
    };
    book.kernels = Some(serde_json::to_value(spec).map_err(|error| error.to_string())?);
    studio_catalog_with(command(), Some(("--save", &book)))
}

fn studio_command() -> Command {
    let studio = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut command = Command::new("python3");
    command.arg(studio.join("build_catalog.py"));
    command
}

fn studio_catalog<T: serde::de::DeserializeOwned, P: serde::Serialize>(
    payload: Option<(&str, &P)>,
) -> Result<T, String> {
    studio_catalog_with(studio_command(), payload)
}

fn studio_catalog_with<T: serde::de::DeserializeOwned, P: serde::Serialize>(
    mut command: Command,
    payload: Option<(&str, &P)>,
) -> Result<T, String> {
    if let Some((action, _)) = payload {
        command.arg(action);
    }
    let payload = payload.map(|(_, body)| serde_json::to_vec(body)).transpose().map_err(|err| err.to_string())?;
    run_author(&mut command, payload.as_deref())
}

pub fn apply_board(scene: &Scenario, dry: bool) -> Result<serde_json::Value, String> {
    apply_board_in(scene, dry, &crate::hold::scenarios_dir())
}

pub(crate) fn apply_board_in(
    scene: &Scenario, dry: bool, root: &std::path::Path,
) -> Result<serde_json::Value, String> {
    if scene.file.is_empty() {
        return Err("Choose a scenario backed by a library file.".into());
    }
    let path = root.join(&scene.file);
    let base = parse_scenario(&path, &scene.source_yaml)
        .ok_or("Reopen the scenario to recover its source document.")?;
    let body = serde_json::json!({
        "file": scene.file, "source": scene.source_yaml, "before": base,
        "after": scene, "dry": dry,
    });
    let mut command = Command::new("python3");
    command.args(["-m", "dmcore.studio_author", "--root"]).arg(root);
    run_author(&mut command, Some(body.to_string().as_bytes()))
}

fn run_author<T: serde::de::DeserializeOwned>(
    command: &mut Command,
    payload: Option<&[u8]>,
) -> Result<T, String> {
    let prototype = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../prototype");
    command
        .env("PYTHONPATH", &prototype)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .current_dir(&prototype)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if payload.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command.spawn().map_err(|err| err.to_string())?;
    if let Some(payload) = payload {
        if let Some(mut input) = child.stdin.take() {
            if let Err(err) = input.write_all(payload) {
                let _ = child.wait();
                return Err(err.to_string());
            }
        }
    }
    let output = child.wait_with_output().map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    serde_json::from_slice(&output.stdout).map_err(|err| err.to_string())
}

pub fn read_scenario(path: &std::path::Path) -> Option<Scenario> {
    let text = fs::read_to_string(path).ok()?;
    parse_scenario(path, &text)
}

fn parse_scenario(path: &std::path::Path, text: &str) -> Option<Scenario> {
    let value: Value = serde_yaml::from_str(text).ok()?;
    let map = value.as_mapping()?;
    let id = field(map, "id");
    let starting = field(map, "starting_location");
    if id.is_empty() || starting.is_empty() {
        return None;
    }
    let places = places_of(map.get(Value::String("locations".into())));
    if places.is_empty() {
        return None;
    }
    Some(Scenario {
        id,
        title: field(map, "title"),
        ruleset: field(map, "ruleset"),
        file: path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_string(),
        source_yaml: text.to_owned(),
        description: field(map, "description"),
        setup: field(map, "setup"),
        voice: field(map, "voice"),
        art: String::new(),
        starting,
        places,
        people: people_of(map.get(Value::String("npcs".into()))),
        items: items_of(map.get(Value::String("items".into()))),
        facts: facts_of(map.get(Value::String("facts".into()))),
        aims: aims_of(map.get(Value::String("objectives".into()))),
        threats: threats_of(map.get(Value::String("encounters".into()))),
        sheets: sheets_of(map.get(Value::String("party".into()))),
    })
}

fn places_of(value: Option<&Value>) -> Vec<Place> {
    rows(value)
        .filter_map(|map| {
            let id = field(map, "id");
            if id.is_empty() {
                return None;
            }
            Some(Place {
                id,
                name: field(map, "name"),
                description: field(map, "description"),
                exits: id_list(map.get(Value::String("exits".into()))),
                features: features_of(map.get(Value::String("features".into()))),
                ambience: field(map, "ambience"),
                ambience_gain: field(map, "ambience_gain"),
                ambience_triggers: Vec::new(),
                layers: layers_of(map.get(Value::String("ambience_layers".into()))),
                music: field(map, "music"),
                music_gain: field(map, "music_gain"),
                surface: field(map, "surface"),
                clock: clock_of(map.get(Value::String("clock".into()))),
                climate: match map.get(Value::String("environment".into())) {
                    Some(Value::String(text)) => text.trim().to_string(),
                    _ => String::new(),
                },
                environment: json_text(map.get(Value::String("modifies".into()))),
                doors: doors_of(map.get(Value::String("doors".into()))),
            })
        })
        .collect()
}

fn features_of(value: Option<&Value>) -> Vec<Feature> {
    rows(value)
        .filter_map(|map| {
            let id = field(map, "id");
            if id.is_empty() {
                return None;
            }
            let sounds = map.get(Value::String("sounds".into())).and_then(Value::as_mapping);
            let check = map.get(Value::String("check".into())).and_then(Value::as_mapping);
            let prose = map.get(Value::String("prose".into())).and_then(Value::as_mapping);
            Some(Feature {
                id,
                name: field(map, "name"),
                text: field(map, "text"),
                words: id_list(map.get(Value::String("words".into()))).join(", "),
                hidden: flag(map, "hidden"),
                check: Check {
                    ability: check.map(|row| field(row, "ability")).unwrap_or_default(),
                    tag: check.map(|row| field(row, "tag")).unwrap_or_default(),
                    dc: check.map(|row| field(row, "dc")).unwrap_or_default(),
                    partial: check.map(|row| field(row, "partial")).unwrap_or_default(),
                },
                prose: Prose {
                    fail: prose.map(|row| field(row, "fail")).unwrap_or_default(),
                    partial: prose.map(|row| field(row, "partial")).unwrap_or_default(),
                    open: prose.map(|row| field(row, "open")).unwrap_or_default(),
                },
                fail_sound: sound_at(sounds, "fail"),
                partial_sound: sound_at(sounds, "partial"),
                open_sound: sound_at(sounds, "open"),
            })
        })
        .collect()
}

fn people_of(value: Option<&Value>) -> Vec<Person> {
    rows(value)
        .filter_map(|map| {
            let id = field(map, "id");
            if id.is_empty() {
                return None;
            }
            let line_map = map.get(Value::String("lines".into())).and_then(Value::as_mapping);
            let mut line_keys: Vec<String> = crate::model::NPC_LINES
                .iter()
                .map(|key| (*key).to_string())
                .collect();
            if let Some(line_map) = line_map {
                for key in line_map.keys() {
                    let name = scalar(key);
                    if !name.is_empty() && !line_keys.iter().any(|row| row == &name) {
                        line_keys.push(name);
                    }
                }
            }
            let lines = line_keys
                .into_iter()
                .filter(|key| key != "plea_dc" && key != "knife_dc")
                .map(|key| {
                    let text = line_map
                        .and_then(|row| row.get(Value::String(key.clone())))
                        .map(scalar)
                        .unwrap_or_default();
                    (key, text)
                })
                .collect();
            Some(Person {
                id,
                name: field(map, "name"),
                personality: field(map, "personality"),
                motivations: field(map, "motivations"),
                place: field(map, "location"),
                portrait: field(map, "portrait"),
                knowledge: lines_text(map.get(Value::String("knowledge".into()))),
                relationships: lines_text(map.get(Value::String("relationships".into()))),
                reacts_to: id_list(map.get(Value::String("reacts_to".into()))).join(", "),
                plea_dc: line_map
                    .and_then(|row| row.get(Value::String("plea_dc".into())))
                    .map(scalar)
                    .unwrap_or_default(),
                knife_dc: line_map
                    .and_then(|row| row.get(Value::String("knife_dc".into())))
                    .map(scalar)
                    .unwrap_or_default(),
                lines,
                sounds: {
                    let sounds = map.get(Value::String("sounds".into())).and_then(Value::as_mapping);
                    crate::model::NPC_LINES
                        .iter()
                        .map(|key| ((*key).to_string(), sound_at(sounds, key)))
                        .collect()
                },
            })
        })
        .collect()
}

fn items_of(value: Option<&Value>) -> Vec<Item> {
    rows(value)
        .filter_map(|map| {
            let id = field(map, "id");
            if id.is_empty() {
                return None;
            }
            let sounds = map.get(Value::String("sounds".into())).and_then(Value::as_mapping);
            Some(Item {
                id,
                name: field(map, "name"),
                at: field(map, "at"),
                feature: field(map, "feature"),
                kind: {
                    let kind = field(map, "kind");
                    if kind.is_empty() {
                        "generic".into()
                    } else {
                        kind
                    }
                },
                tucked: flag(map, "tucked"),
                note: field(map, "found"),
                text: field(map, "text"),
                journal: field(map, "journal"),
                discovers: id_list(map.get(Value::String("discovers".into()))).join(", "),
                effect: json_text(map.get(Value::String("effect".into()))),
                abilities: json_text(map.get(Value::String("abilities".into()))),
                read_sound: sound_at(sounds, "read"),
                take_sound: sound_at(sounds, "take"),
            })
        })
        .collect()
}

fn facts_of(value: Option<&Value>) -> Vec<Fact> {
    rows(value)
        .filter_map(|map| {
            let id = field(map, "id");
            if id.is_empty() {
                return None;
            }
            Some(Fact {
                id,
                text: field(map, "text"),
                gm_only: field(map, "kind") == "gm_secret",
                known_by: id_list(map.get(Value::String("known_by".into()))).join(", "),
            })
        })
        .collect()
}

fn aims_of(value: Option<&Value>) -> Vec<crate::model::Aim> {
    value.and_then(Value::as_sequence).into_iter().flatten().enumerate()
        .filter_map(|(origin, row)| row.as_mapping().map(|map| (origin, map)))
        .map(|(origin, map)| crate::model::Aim {
            origin: Some(origin),
            name: field(map, "name"),
            description: field(map, "description"),
            when: {
                let when = field(map, "when");
                if when.is_empty() { "start".into() } else { when }
            },
        })
        .filter(|aim| !aim.name.is_empty())
        .collect()
}

fn threats_of(value: Option<&Value>) -> Vec<Threat> {
    rows(value)
        .filter_map(|map| {
            let id = field(map, "id");
            if id.is_empty() {
                return None;
            }
            Some(Threat {
                id,
                name: field(map, "name"),
                trigger: field(map, "trigger"),
                note: field(map, "note"),
                place: field(map, "location"),
                enemies: json_text(map.get(Value::String("enemies".into()))),
                reward: json_text(map.get(Value::String("reward".into()))),
            })
        })
        .collect()
}

fn sheets_of(value: Option<&Value>) -> Vec<Sheet> {
    rows(value)
        .filter_map(|map| {
            let id = field(map, "id");
            if id.is_empty() {
                return None;
            }
            let name = {
                let name = field(map, "name");
                if name.is_empty() { id.clone() } else { name }
            };
            Some(Sheet {
                id,
                name,
                note: sheet_note(map),
                fields: sheet_fields(map),
            })
        })
        .collect()
}

fn sheet_note(map: &serde_yaml::Mapping) -> String {
    let mut lines = Vec::new();
    for (label, key) in [
        ("HP", "hp"),
        ("Sanity", "sanity"),
        ("AC", "ac"),
        ("Luck", "luck"),
    ] {
        let value = field(map, key);
        if !value.is_empty() {
            lines.push(format!("{label} {value}"));
        }
    }
    for key in ["characteristics", "abilities", "skills"] {
        if let Some(pairs) = pairs(map.get(Value::String(key.into()))) {
            if !pairs.is_empty() {
                lines.push(pairs);
            }
        }
    }
    lines.join("\n")
}

fn pairs(value: Option<&Value>) -> Option<String> {
    let map = value?.as_mapping()?;
    let mut keys: Vec<&Value> = map.keys().collect();
    keys.sort_by(|a, b| scalar(a).cmp(&scalar(b)));
    let line = keys
        .into_iter()
        .filter_map(|key| {
            let name = scalar(key);
            let amount = scalar(map.get(key)?);
            if name.is_empty() {
                None
            } else {
                Some(format!("{name} {amount}"))
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some(line)
}

fn rows(value: Option<&Value>) -> impl Iterator<Item = &serde_yaml::Mapping> {
    value
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .filter_map(Value::as_mapping)
}

fn id_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::String(text)) => text
            .split(',')
            .map(|part| part.trim().to_string())
            .filter(|part| !part.is_empty())
            .collect(),
        Some(Value::Sequence(rows)) => rows
            .iter()
            .filter_map(|row| match row {
                Value::String(text) => Some(text.clone()),
                Value::Mapping(map) => {
                    let id = field(map, "id");
                    if id.is_empty() { None } else { Some(id) }
                }
                _ => None,
            })
            .filter(|id| !id.is_empty())
            .collect(),
        _ => Vec::new(),
    }
}

fn lines_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.trim().to_string(),
        _ => lines(value),
    }
}

fn json_text(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(value) => serde_json::to_string_pretty(value).unwrap_or_default(),
    }
}

fn flag(map: &serde_yaml::Mapping, key: &str) -> bool {
    match map.get(Value::String(key.into())) {
        Some(Value::Bool(value)) => *value,
        Some(Value::String(text)) => text == "true",
        _ => false,
    }
}

fn sound_at(map: Option<&serde_yaml::Mapping>, key: &str) -> Sound {
    let Some(value) = map.and_then(|row| row.get(Value::String(key.into()))) else {
        return Sound::default();
    };
    match value {
        Value::String(file) => Sound {
            file: file.clone(),
            ..Default::default()
        },
        Value::Mapping(row) => Sound {
            file: field(row, "file"),
            gain: field(row, "gain"),
        },
        _ => Sound::default(),
    }
}

fn layers_of(value: Option<&Value>) -> Vec<Layer> {
    let Some(Value::Sequence(rows)) = value else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| match row {
            Value::String(file) => Some(Layer {
                file: file.clone(),
                gain: "0.32".into(),
                ..Default::default()
            }),
            Value::Mapping(map) => {
                let gain = field(map, "gain");
                Some(Layer {
                    file: field(map, "file"),
                    gain: if gain.is_empty() { "0.32".into() } else { gain },
                    ..Default::default()
                })
            }
            _ => None,
        })
        .collect()
}

fn clock_of(value: Option<&Value>) -> Vec<ClockBeat> {
    rows(value)
        .map(|map| ClockBeat {
            after_round: field(map, "after_round"),
            verb: {
                let verb = field(map, "do");
                if verb.is_empty() { "note".into() } else { verb }
            },
            encounter: field(map, "encounter"),
            text: field(map, "text"),
        })
        .collect()
}

fn doors_of(value: Option<&Value>) -> Vec<Door> {
    rows(value)
        .filter_map(|map| {
            let to = field(map, "to");
            if to.is_empty() {
                None
            } else {
                Some(Door {
                    to,
                    locked: flag(map, "locked"),
                    opens_with: field(map, "opens_with"),
                })
            }
        })
        .collect()
}

fn sheet_fields(map: &serde_yaml::Mapping) -> Vec<SheetField> {
    let prefer = [
        "name",
        "occupation",
        "background",
        "hp",
        "max_hp",
        "ac",
        "sanity",
        "luck",
        "to_hit",
        "damage",
        "age",
    ];
    let mut keys: Vec<String> = map
        .keys()
        .map(scalar)
        .filter(|key| !key.is_empty() && key != "id" && key != "name")
        .collect();
    keys.sort_by_key(|key| {
        (
            prefer.iter().position(|row| row == key).unwrap_or(100),
            key.clone(),
        )
    });
    keys.into_iter()
        .filter_map(|key| {
            let value = map.get(Value::String(key.clone()))?;
            let (text, long) = match value {
                Value::Mapping(_) | Value::Sequence(_) => (json_text(Some(value)), true),
                other => {
                    let text = scalar(other);
                    (text.clone(), text.contains('\n') || text.len() > 80)
                }
            };
            Some(SheetField {
                key,
                value: text,
                long,
            })
        })
        .collect()
}

fn lines(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_sequence)
        .map(|rows| {
            rows.iter()
                .map(scalar)
                .filter(|line| !line.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

fn field(map: &serde_yaml::Mapping, key: &str) -> String {
    map.get(Value::String(key.into()))
        .map(scalar)
        .unwrap_or_default()
}

fn scalar(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_string(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_save_checks_revision_and_keeps_other_drafts_out_of_the_profile() {
        let root = std::env::temp_dir().join(format!("studio-engine-save-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        struct Overlay(PathBuf);
        impl Drop for Overlay {
            fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
        }
        let root = Overlay(root);
        let command = || {
            let mut command = Command::new("python3");
            command.args(["-c", r#"
import runpy, sys
from pathlib import Path
from dmcore import systems
systems.OVERLAY_DIR = Path(sys.argv.pop(1))
runpy.run_path(sys.argv.pop(1), run_name="__main__")
"#]);
            command.arg(&root.0)
                .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("build_catalog.py"));
            command
        };
        let catalog: RulesFile = studio_catalog_with(command(), None::<(&str, &Book)>).unwrap();
        let spec: KernelSpec = serde_json::from_value(catalog.kernel_catalog.templates[KernelSpec::HOST].clone()).unwrap();
        let mut working: Book = serde_json::from_value(serde_json::json!({
            "id": "studio-engine-test", "name": "Engine Sample", "family": "ember",
            "runs": false, "says": "", "chapters": [],
        })).unwrap();
        let saved = save_kernel_with(&working, &spec, command).unwrap();
        assert_eq!(saved.kernels, Some(serde_json::to_value(&spec).unwrap()));
        assert_ne!(saved.runtime_status, "book_only");
        assert!(save_kernel_with(&working, &spec, command).is_err());

        working = saved;
        let rail = working.screens.rail.iter_mut().find(|row| row.id == "play").unwrap();
        let published_label = std::mem::replace(&mut rail.label, "Unsaved screen label".into());
        let mut next = spec;
        next.resources[0].label = "Energy".into();
        let saved = save_kernel_with(&working, &next, command).unwrap();
        assert_eq!(saved.kernels, Some(serde_json::to_value(&next).unwrap()));
        assert_eq!(saved.screens.rail.iter().find(|row| row.id == "play").unwrap().label, published_label);
        assert!(save_kernel_with(&working, &next, command).unwrap_err().contains("changed on disk"));
    }
}
