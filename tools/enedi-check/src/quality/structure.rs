//! `verify-architecture`: who may depend on whom, read from every tracked file.
//!
//! `.cursor/rules/02-architecture.mdc` says it in words. The commit hook only reads the
//! lines a change adds (`crate::architecture`). This reads the whole tree.

use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

/// Crates the port removed. None may come back into a lock file.
const RETIRED: [&str; 3] = ["pyo3", "maturin", "mnestic"];

/// Crates that draw or listen. The rules run without any of them.
const SCREENS: [&str; 5] = ["rune", "winit", "wgpu", "cpal", "studio"];

/// The folders whose crates ship or drive what ships.
const LOCKED: [&str; 5] = ["core", "studio", "web", "platform/services", "e2e"];

/// The files that may write a campaign's tables. Every other file asks one of these.
/// `game_files.rs` writes in the copy that it makes for Stats, never in the save.
const SAVES: [&str; 4] = [
    "core/src/store.rs",
    "core/src/host_store.rs",
    "core/src/campaign_backup.rs",
    "core/src/game_files.rs",
];

fn files(folder: &Path, found: &mut Vec<PathBuf>) -> Result<(), String> {
    let listed = fs::read_dir(folder).map_err(|err| format!("{}: {err}", folder.display()))?;
    for entry in listed {
        let path = entry.map_err(|err| err.to_string())?.path();
        if path.is_dir() {
            files(&path, found)?;
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            found.push(path);
        }
    }
    Ok(())
}

/// The names under `[dependencies]` and every other dependency table of a manifest.
fn dependencies(manifest: &toml::Table) -> Vec<String> {
    let mut names = Vec::new();
    for (key, value) in manifest {
        let Some(table) = value.as_table() else {
            continue;
        };
        if key.ends_with("dependencies") && key != "dev-dependencies" {
            names.extend(table.iter().map(|(name, value)| {
                let real = value.get("package").and_then(toml::Value::as_str);
                real.unwrap_or(name).to_string()
            }));
        } else if key == "target" {
            // A system by its name, such as x86_64-pc-windows-msvc, or by a cfg(...) rule.
            let systems = table.values().filter_map(toml::Value::as_table);
            names.extend(systems.flat_map(dependencies));
        }
    }
    names
}

fn code(line: &str) -> bool {
    !line.trim_start().starts_with("//")
}

/// What a line of Studio, or of the website, does that only the rules core may do.
fn decides(line: &str) -> Option<&'static str> {
    if !code(line) {
        None
    } else if line.contains("apply_command(") {
        Some("changes a game itself. Ask the table host instead")
    } else if line.contains("enedi_core::executor") || line.contains("rusqlite") {
        Some("reaches past the table host into the rules or a save")
    } else {
        None
    }
}

fn writes_a_save(line: &str) -> bool {
    let line = line.to_ascii_lowercase();
    let verbs = [
        "insert into ",
        "insert or replace into ",
        "update ",
        "delete from ",
    ];
    let tables = ["campaigns", "session_host", "action_log", "roll_log"];
    code(&line)
        && verbs.iter().any(|verb| {
            tables
                .iter()
                .any(|table| line.contains(&format!("{verb}{table}")))
        })
}

fn tests(path: &str) -> bool {
    path.contains("/tests/") || path.ends_with("/tests.rs")
}

pub fn faults(root: &Path) -> Result<Vec<String>, String> {
    let mut faults = Vec::new();
    let read =
        |path: &Path| fs::read_to_string(path).map_err(|err| format!("{}: {err}", path.display()));
    let own_tests = Regex::new(r"#\[cfg\(test\)\]\r?\n(pub(\(crate\))? )?mod \w+ \{")
        .map_err(|err| err.to_string())?;
    for (tree, screen) in [("core/src", false), ("studio/src", true), ("web/src", true)] {
        let mut found = Vec::new();
        files(&root.join(tree), &mut found)?;
        found.sort();
        for path in found {
            let short = path.strip_prefix(root).unwrap_or(&path);
            let name = short.to_string_lossy().replace('\\', "/");
            if tests(&name) {
                continue;
            }
            let text = read(&path)?;
            // A file keeps its own tests at its end.
            let text = own_tests.split(&text).next().unwrap_or_default();
            for (at, line) in text.lines().enumerate() {
                let at = at + 1;
                if let Some(why) = decides(line).filter(|_| screen) {
                    faults.push(format!("{name}:{at} {why}"));
                }
                if !SAVES.contains(&name.as_str()) && writes_a_save(line) {
                    faults.push(format!("{name}:{at} writes a campaign outside the store"));
                }
            }
        }
    }
    let manifest: toml::Table = read(&root.join("core/Cargo.toml"))?
        .parse()
        .map_err(|err| format!("core/Cargo.toml: {err}"))?;
    for name in dependencies(&manifest) {
        if SCREENS.contains(&name.as_str()) {
            faults.push(format!("core/Cargo.toml: the rules depend on {name}"));
        }
    }
    for folder in LOCKED {
        let lock = read(&root.join(folder).join("Cargo.lock"))?;
        for name in RETIRED {
            if lock.contains(&format!("name = \"{name}\"")) {
                faults.push(format!("{folder}/Cargo.lock: {name} is back"));
            }
        }
    }
    Ok(faults)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quality::register::tests::repo;
    use crate::tempdir::TempDir;

    #[test]
    fn this_repository_keeps_the_rules_in_the_core() {
        assert_eq!(faults(&repo()), Ok(Vec::new()));
    }

    #[test]
    fn a_dependency_of_one_system_is_read() {
        let manifest = "[dependencies]\na = \"1\"\n[target.'cfg(unix)'.dependencies]\nb = \"1\"\n\
            [target.x86_64-pc-windows-msvc.dependencies]\nc = { package = \"rune\" }\n\
            [dev-dependencies]\nd = \"1\"\n";
        let names = dependencies(&manifest.parse().unwrap());
        assert_eq!(names, ["a", "b", "rune"]);
    }

    #[test]
    fn each_fault_is_found_in_a_tree_that_has_it() {
        let dir = TempDir::new("structure").unwrap();
        let put = |name: &str, text: &str| {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        for folder in LOCKED {
            put(&format!("{folder}/Cargo.lock"), "");
        }
        put("core/Cargo.toml", "[dependencies]\nserde = \"1\"\n");
        put("core/src/store.rs", "\"UPDATE campaigns SET a = 1\"\n");
        put("web/src/lib.rs", "// apply_command( is a word here\n");
        put(
            "studio/src/desk.rs",
            "fn a() {}\n#[cfg(test)]\nmod tests {\n apply_command(a, b);\n}\n",
        );
        assert_eq!(faults(dir.path()), Ok(Vec::new()));

        put("studio/src/desk.rs", "let x = apply_command(a, b);\n");
        put("core/src/stats.rs", "\"DELETE FROM campaigns\"\n");
        put(
            "core/Cargo.toml",
            "[target.'cfg(unix)'.dependencies]\nscreen = { package = \"rune\", version = \"1\" }\n",
        );
        put("web/Cargo.lock", "[[package]]\nname = \"pyo3\"\n");
        let found = faults(dir.path()).unwrap();
        for part in [
            "desk.rs:1 ",
            "stats.rs:1 ",
            "depend on rune",
            "pyo3 is back",
        ] {
            assert!(found.iter().any(|fault| fault.contains(part)), "{found:?}");
        }
        assert_eq!(found.len(), 4, "{found:?}");
    }
}
