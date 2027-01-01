//! Loads fingerprints of the shipped scenarios, rulebooks and art into the shop's
//! database, so that the store flags an upload that copies them.
//!
//!   DATABASE_URL=<the owner's connection> cargo run --bin fingerprint_catalog
//!
//! `--print` writes them to the screen as JSON, one item to a line, and changes
//! nothing. Any other argument is the folder to read in place of `engine`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use enedi_core::platform::checks::{allowed, ext, fingerprint, Package, PackageFile};
use enedi_core::platform::connect_database;
use serde_json::{json, Value};

struct Item {
    key: String,
    title: String,
    files: Vec<PackageFile>,
}

impl Item {
    /// The fingerprint that the shop keeps, which has no preview of the text.
    fn print(self) -> Value {
        let mut print = fingerprint(&Package {
            manifest: Value::Null,
            files: self.files,
            cover: None,
        });
        print
            .as_object_mut()
            .expect("a fingerprint is an object")
            .remove("preview");
        json!({"item_key": self.key, "title": self.title, "fingerprint": print})
    }
}

fn main() -> ExitCode {
    let mut root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../engine"));
    let mut print = false;
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "--print" => print = true,
            folder => root = folder.into(),
        }
    }
    match catalogue(&root).and_then(|items| if print { show(items) } else { save(items) }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

fn show(items: Vec<Item>) -> Result<(), String> {
    for item in items {
        println!("{}", item.print());
    }
    Ok(())
}

fn save(items: Vec<Item>) -> Result<(), String> {
    let address = std::env::var("DATABASE_URL")
        .map_err(|_| "Set DATABASE_URL to the shop database owner's connection.".to_string())?;
    let mut database = connect_database(&address)?;
    for item in items {
        let row = item.print();
        let (key, title) = (row["item_key"].as_str(), row["title"].as_str());
        let print = &row["fingerprint"];
        database
            .execute(
                "insert into catalog_fingerprints (item_key, title, fingerprint, updated_at)
                 values ($1, $2, $3::text::jsonb, now())
                 on conflict (item_key) do update set title = excluded.title,
                   fingerprint = excluded.fingerprint, updated_at = now()",
                &[&key, &title, &print.to_string()],
            )
            .map_err(|why| format!("{} was not saved: {why}", row["item_key"]))?;
        println!(
            "{}: {} files, {} images, {} words",
            key.unwrap_or_default(),
            print["files"].as_array().map_or(0, Vec::len),
            print["images"].as_array().map_or(0, Vec::len),
            print["words"]
        );
    }
    Ok(())
}

/// The names in a folder, in order.
fn names(folder: &Path) -> Result<Vec<String>, String> {
    let read = |why: std::io::Error| format!("{} did not open: {why}", folder.display());
    let mut names = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(read)? {
        names.push(entry.map_err(read)?.file_name().to_string_lossy().into());
    }
    names.sort();
    Ok(names)
}

fn file(folder: &Path, name: &str, path: String) -> Result<PackageFile, String> {
    let from = folder.join(name);
    Ok(PackageFile {
        data: std::fs::read(&from).map_err(|why| format!("{}: {why}", from.display()))?,
        ext: ext(name),
        path,
    })
}

/// Every file below a folder that a package may hold.
fn below(folder: &Path, prefix: &str, files: &mut Vec<PackageFile>) -> Result<(), String> {
    for name in names(folder)? {
        if name.starts_with('.') {
            continue;
        }
        if folder.join(&name).is_dir() {
            below(&folder.join(&name), &format!("{prefix}{name}/"), files)?;
        } else if allowed(&ext(&name)) {
            files.push(file(folder, &name, format!("{prefix}{name}"))?);
        }
    }
    Ok(())
}

/// A scenario's own title, as its first unindented `title:` gives it.
fn title(text: &str) -> Option<String> {
    let line = text.lines().find_map(|line| line.strip_prefix("title:"))?;
    let line = line.trim();
    let line = line.strip_prefix(['"', '\'']).unwrap_or(line);
    let line = line.strip_suffix(['"', '\'']).unwrap_or(line).trim();
    (!line.is_empty()).then(|| line.to_string())
}

fn catalogue(root: &Path) -> Result<Vec<Item>, String> {
    let (scenarios, rulesets) = (root.join("scenarios"), root.join("rulesets"));
    let beside = names(&scenarios)?;
    let mut items = Vec::new();
    for name in &beside {
        let Some(stem) = name.strip_suffix(".yaml").or(name.strip_suffix(".yml")) else {
            continue;
        };
        let mut files = vec![file(&scenarios, name, name.clone())?];
        files[0].ext = "yaml".into();
        let title = title(&String::from_utf8_lossy(&files[0].data));
        for side in &beside {
            let folder = scenarios.join(side);
            if side.starts_with(&format!("{stem}.")) && side != name && folder.is_dir() {
                below(&folder, &format!("{side}/"), &mut files)?;
            }
        }
        items.push(Item {
            key: format!("scenario:{stem}"),
            title: title.unwrap_or_else(|| stem.to_string()),
            files,
        });
    }
    for name in names(&rulesets)? {
        if let Some(stem) = name.strip_suffix(".json") {
            items.push(Item {
                key: format!("ruleset:{stem}"),
                title: stem.to_string(),
                files: vec![file(&rulesets, &name, name.clone())?],
            });
        }
    }
    for shelf in ["library.art", "library.icons"] {
        let folder = scenarios.join(shelf);
        if folder.is_dir() {
            let mut files = Vec::new();
            below(&folder, &format!("{shelf}/"), &mut files)?;
            items.push(Item {
                key: format!("art:{shelf}"),
                title: format!("Built-in {}", shelf.trim_start_matches("library.")),
                files,
            });
        }
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shipped_scenario_rulebook_and_picture_shelf_has_a_fingerprint() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine");
        let items = catalogue(&root).unwrap();
        let find = |key: &str| {
            let found = items.iter().find(|item| item.key == key);
            found.unwrap_or_else(|| panic!("no {key}"))
        };
        assert_eq!(
            find("scenario:nightmare_dicebound").title,
            "The Bell's Red Requiem"
        );
        assert!(find("scenario:nightmare_dicebound").files.len() > 1);
        assert_eq!(find("ruleset:dicebound").files.len(), 1);
        assert_eq!(find("art:library.icons").title, "Built-in icons");
        let written = names(&root.join("scenarios")).unwrap();
        let written = written
            .iter()
            .filter(|name| name.ends_with(".yaml"))
            .count();
        let listed = items
            .iter()
            .filter(|item| item.key.starts_with("scenario:"));
        assert_eq!(listed.count(), written);
    }

    #[test]
    fn a_title_loses_its_quotes_and_an_inner_one_is_not_it() {
        assert_eq!(title("id: x\ntitle: \"The Fog\"\n").unwrap(), "The Fog");
        assert_eq!(title("title: 'Fog' \n").unwrap(), "Fog");
        assert_eq!(title("places:\n  title: Fog\n"), None);
    }

    #[test]
    fn the_kept_print_has_no_preview() {
        let row = Item {
            key: "ruleset:fog".into(),
            title: "Fog".into(),
            files: vec![PackageFile {
                path: "fog.json".into(),
                data: br#"{"says": "Roll a pool of fog dice."}"#.to_vec(),
                ext: "json".into(),
            }],
        }
        .print();
        assert!(row["fingerprint"]["preview"].is_null());
        assert_eq!(row["fingerprint"]["files"][0]["path"], "fog.json");
    }
}
