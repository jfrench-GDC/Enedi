//! Every book and scenario that a release shipped is opened by today's table host.
//!
//! A person's library may hold a copy of any of them. The releases are read from their
//! git tags, so a new release is covered without anybody adding it here. Games that were
//! played on a release are kept and tried by `core/tests/kept_games.rs`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::tempdir::TempDir;

/// A game for a rulebook that no scenario of its release plays.
const PLAIN: &str = "title: A bare room
starting_location: room
locations: [{id: room, name: Room}]
party: [{id: ada, name: Ada}]
objectives: [{name: Look around, description: See the room.}]
";

const RELEASES: &str = "v*-build.*";
/// Shipped as a title only: no release could play it, and each said so.
const TITLE_ONLY: &str = "rulesets/deathtodice.json";
const SHIPPED: &str = "packaging/content-allowlist.txt";
const CONTENT: [&str; 2] = ["engine/rulesets", "engine/scenarios"];

fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let ran = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|err| format!("git {}: {err}", args.join(" ")))?;
    if ran.status.success() {
        Ok(String::from_utf8_lossy(&ran.stdout).trim().to_string())
    } else {
        let why = String::from_utf8_lossy(&ran.stderr);
        Err(format!("git {}: {}", args.join(" "), why.trim()))
    }
}

/// The releases whose content differs from that of the release before them.
fn releases(root: &Path) -> Result<Vec<String>, String> {
    let tags = git(root, &["tag", "--list", RELEASES, "--sort=version:refname"])?;
    let mut seen = BTreeSet::new();
    let mut found = vec![];
    for tag in tags.lines() {
        let trees: Result<Vec<String>, String> = CONTENT
            .iter()
            .map(|folder| git(root, &["rev-parse", &format!("{tag}:{folder}")]))
            .collect();
        if seen.insert(trees?) {
            found.push(tag.to_string());
        }
    }
    match found.is_empty() {
        true => Err("this clone has no release tags: git fetch --tags".into()),
        false => Ok(found),
    }
}

/// The content of one release in `folder`, as its app held it.
fn unpack(root: &Path, tag: &str, folder: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(folder).map_err(|err| err.to_string())?;
    let archive = folder.join("content.tar");
    let out = format!("--output={}", archive.display());
    let mut words = vec!["archive", "--format=tar", &out, tag];
    words.extend(CONTENT);
    git(root, &words)?;
    let unpacked = Command::new("tar")
        .args(["-xf", "content.tar"])
        .current_dir(folder)
        .status();
    match unpacked {
        Ok(status) if status.success() => Ok(folder.join("engine")),
        other => Err(format!("{tag} could not be unpacked: {other:?}")),
    }
}

fn files(folder: &Path, kind: &str) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(folder).map_err(|err| format!("{}: {err}", folder.display()))?;
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == kind))
        .collect();
    found.sort();
    Ok(found)
}

/// The games that a release shipped, and a bare one for each rulebook that it shipped.
/// The list names each of those in full, and has patterns only for pictures and sound.
fn games(engine: &Path, list: &str) -> Result<Vec<PathBuf>, String> {
    let shipped = |path: &Path| {
        let name = path.strip_prefix(engine).unwrap_or(path).to_string_lossy();
        let name = name.replace('\\', "/");
        list.lines().any(|line| line.trim() == name)
    };
    let shelf = engine.join("scenarios");
    let mut found = files(&shelf, "yaml")?;
    // A journal belongs to the game beside it.
    found.retain(|path| shipped(path) && !path.to_string_lossy().ends_with("_journal.yaml"));
    for book in files(&engine.join("rulesets"), "json")? {
        if !shipped(&book) || book.ends_with(TITLE_ONLY) {
            continue;
        }
        let id = book.file_stem().unwrap_or_default().to_string_lossy();
        let text = format!("id: bare-{id}\nruleset: {id}\n{PLAIN}");
        let game = shelf.join(format!("bare-{id}.yaml"));
        fs::write(&game, text).map_err(|err| err.to_string())?;
        found.push(game);
    }
    Ok(found)
}

pub fn open(root: &Path) -> Result<String, String> {
    let host = root.join(format!(
        "core/target/debug/enedi_host{}",
        std::env::consts::EXE_SUFFIX
    ));
    if !host.is_file() {
        return Err(format!("{} is not built", host.display()));
    }
    let work = TempDir::new("older-books").map_err(|err| err.to_string())?;
    let (mut opened, mut faults) = (0, vec![]);
    let releases = releases(root)?;
    for tag in &releases {
        let engine = unpack(root, tag, &work.path().join(tag))?;
        let list = git(root, &["show", &format!("{tag}:{SHIPPED}")])?;
        for scenario in games(&engine, &list)? {
            let said = Command::new(&host)
                .args(["--validate", "--scenario"])
                .arg(&scenario)
                .env("DM_CONTENT", &engine)
                .env("DM_ENGINE_DIR", root.join("engine"))
                .stdin(Stdio::null())
                .output()
                .map_err(|err| err.to_string())?;
            let text = String::from_utf8_lossy(&said.stdout);
            if said.status.success() && text.contains("is play-ready") {
                opened += 1;
            } else {
                let name = scenario.file_name().unwrap_or_default().to_string_lossy();
                let why = String::from_utf8_lossy(&said.stderr);
                faults.push(format!("{tag} {name}: {}{}", text.trim(), why.trim()));
            }
        }
    }
    match faults.is_empty() {
        true => Ok(format!(
            "{opened} games and rulebooks of the {} releases whose content differs open",
            releases.len()
        )),
        false => Err(faults.join("\n")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quality::register::tests::repo;

    #[test]
    fn every_rulebook_gets_a_game_and_a_journal_is_none() {
        let dir = TempDir::new("older").unwrap();
        for file in [
            "scenarios/a.yaml",
            "scenarios/a_journal.yaml",
            "rulesets/b.json",
            "rulesets/held-back.json",
        ] {
            let path = dir.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x").unwrap();
        }
        let found = games(
            dir.path(),
            "# What ships
scenarios/a.yaml
scenarios/a_journal.yaml
rulesets/b.json
",
        )
        .unwrap();
        let names: Vec<_> = found.iter().filter_map(|path| path.file_name()).collect();
        assert_eq!(names, ["a.yaml", "bare-b.yaml"]);
        let bare = fs::read_to_string(&found[1]).unwrap();
        assert!(bare.contains("\nruleset: b\n"), "{bare}");
    }

    #[test]
    fn a_clone_without_releases_says_what_to_fetch() {
        let dir = TempDir::new("older").unwrap();
        git(dir.path(), &["init", "--quiet"]).unwrap();
        let why = releases(dir.path()).unwrap_err();
        assert!(why.contains("git fetch --tags"), "{why}");
        assert!(git(&repo(), &["no-such-command"]).is_err());
    }
}
