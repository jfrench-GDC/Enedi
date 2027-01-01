//! How fast this build compiles, previews, loads, saves and plays the shipped
//! games. Prints the standard report, and fails when a time passes its limit.
//!
//! `enedi_measure [--content FOLDER] [--limits FILE] [--rounds N]`

use std::path::{Path, PathBuf};

use enedi_core::{content, document, measure, rules_file, scenario_file, table_cli, try_it};
use serde_json::{json, Value};

const LIMITS: &str = include_str!("../../data/performance-limits.json");
const USAGE: &str = "Usage: enedi_measure [--content FOLDER] [--limits FILE] [--rounds N]";

struct Asked {
    /// Holds `rulesets`, `scenarios` and `demos`.
    content: PathBuf,
    limits: Value,
    rounds: usize,
}

fn main() {
    let done = asked().and_then(|asked| {
        for _ in 0..asked.rounds {
            work(&asked.content)?;
        }
        let report = measure::report();
        println!("{report:#}");
        Ok(measure::over(&report, &asked.limits))
    });
    match done {
        Ok(over) if over.is_empty() => {}
        Ok(over) => {
            over.iter().for_each(|line| eprintln!("{line}"));
            std::process::exit(1);
        }
        Err(why) => {
            eprintln!("{why}");
            std::process::exit(2);
        }
    }
}

fn asked() -> Result<Asked, String> {
    let mut asked = Asked {
        content: Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine"),
        limits: serde_json::from_str(LIMITS).map_err(|err| err.to_string())?,
        rounds: 3,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let value = args.next().ok_or(USAGE)?;
        match arg.as_str() {
            "--content" => asked.content = value.into(),
            "--limits" => {
                let text =
                    std::fs::read_to_string(&value).map_err(|err| format!("{value}: {err}"))?;
                asked.limits =
                    serde_json::from_str(&text).map_err(|err| format!("{value}: {err}"))?;
            }
            "--rounds" => {
                asked.rounds = value
                    .parse()
                    .ok()
                    .filter(|rounds| *rounds > 0)
                    .ok_or("--rounds takes a whole number from 1")?;
            }
            _ => return Err(USAGE.into()),
        }
    }
    Ok(asked)
}

/// The files of one folder, always in the same order.
fn files(folder: PathBuf, ending: &str) -> Result<Vec<PathBuf>, String> {
    let read = std::fs::read_dir(&folder).map_err(|err| format!("{}: {err}", folder.display()))?;
    let mut found: Vec<PathBuf> = read
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|have| have == ending))
        .collect();
    found.sort();
    if found.is_empty() {
        return Err(format!("{} holds no {ending} file", folder.display()));
    }
    Ok(found)
}

/// A folder of this run's own, removed with it.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Result<Self, String> {
        let path = std::env::temp_dir().join(format!("enedi-measure-{}", std::process::id()));
        std::fs::create_dir_all(&path).map_err(|err| err.to_string())?;
        Ok(Self(path))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Each kind of work once, on every shipped file that it applies to.
fn work(content: &Path) -> Result<(), String> {
    let made = Folder::new()?;
    for path in files(content.join("rulesets"), "json")? {
        let text = std::fs::read_to_string(&path).map_err(|err| err.to_string())?;
        let book: Value =
            serde_json::from_str(&text).map_err(|err| format!("{}: {err}", path.display()))?;
        document::compile_bundle(&book);
        for action in player_actions(&book["procedures"]) {
            try_it::dispatch(&json!({
                "command": "sample", "document": book["procedures"], "procedure": action,
            }));
        }
        rules_file::save(&made.0, &json!({"id": book["id"], "text": text}))?;
        rules_file::remove(
            &made.0,
            &json!({"id": book["id"], "revision": rules_file::revision(&text)}),
        )?;
    }
    for path in files(content.join("scenarios"), "yaml")? {
        let held = scenario_file::read(&path)?;
        if !held.text.lines().any(|line| line.starts_with("id:")) {
            // A journal that a scenario beside it names.
            continue;
        }
        content::import_table_file(&path.to_string_lossy(), content::TABLE_KEYS)?;
        let copy = made.0.join(path.file_name().unwrap_or_default());
        scenario_file::write(&copy, &held, scenario_file::Expect::New)?;
    }
    for script in files(content.join("demos"), "json")? {
        let name = Path::new(script.file_name().unwrap_or_default()).with_extension("yaml");
        let scenario = content.join("scenarios").join(name);
        table_cli::demo(&scenario.to_string_lossy(), Some("5"), &mut std::io::sink())?;
    }
    Ok(())
}

fn player_actions(document: &Value) -> impl Iterator<Item = &str> {
    document["procedures"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["player_action"] != json!(false))
        .filter_map(|row| row["id"].as_str())
}
