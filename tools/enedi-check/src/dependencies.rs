//! Lockfile parsing and new dependencies on the denylist.
//! Existing dependencies are not failed, even if a name is later denied.

use std::collections::BTreeSet;

const SKIP_KEYS: &[&str] = &[
    "version",
    "features",
    "optional",
    "default-features",
    "path",
    "git",
    "rev",
    "branch",
    "tag",
    "package",
    "registry",
    "workspace",
    "dep",
];

pub fn dependency_names(toml_text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut in_dependencies = false;
    for line in toml_text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_dependencies = trimmed.contains("dependencies");
            continue;
        }
        if !in_dependencies || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, _)) = trimmed.split_once('=') else {
            continue;
        };
        let name = key.trim().trim_matches('"').trim_matches('\'');
        if name.is_empty() || name.contains(' ') || SKIP_KEYS.contains(&name) {
            continue;
        }
        if name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
        {
            names.insert(name.to_string());
        }
    }
    names
}

pub fn newly_denied(old_toml: &str, new_toml: &str, deny: &[String]) -> Vec<String> {
    if deny.is_empty() {
        return Vec::new();
    }
    let old = dependency_names(old_toml);
    let new = dependency_names(new_toml);
    new.difference(&old)
        .filter(|name| deny.iter().any(|denied| denied == *name))
        .map(|name| format!("new dependency {name} is on the quality.toml denylist"))
        .collect()
}

pub fn lockfile_parses(text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("lockfile is empty".to_string());
    }
    toml::from_str::<toml::Value>(text)
        .map(|_| ())
        .map_err(|err| err.to_string())
}

pub fn structured_parses(path: &str, text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err(format!("{path} is empty"));
    }
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".json") {
        serde_json::from_str::<serde_json::Value>(text)
            .map(|_| ())
            .map_err(|err| err.to_string())
    } else if lower.ends_with(".toml") {
        toml::from_str::<toml::Value>(text)
            .map(|_| ())
            .map_err(|err| err.to_string())
    } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
        parse_yaml(text)
    } else {
        Ok(())
    }
}

fn parse_yaml(text: &str) -> Result<(), String> {
    use serde::Deserialize;
    let mut count = 0;
    for document in serde_yaml::Deserializer::from_str(text) {
        serde_yaml::Value::deserialize(document).map_err(|err| err.to_string())?;
        count += 1;
    }
    if count == 0 {
        return Err("yaml contained no document".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{lockfile_parses, newly_denied, structured_parses};

    #[test]
    fn an_existing_denied_crate_is_kept_and_a_new_one_is_rejected() {
        let old = "[dependencies]\nserde = \"1\"\n";
        let new = "[dependencies]\nserde = \"1\"\nrequests = \"0.1\"\n";
        let deny = vec!["requests".to_string(), "serde".to_string()];
        let hits = newly_denied(old, new, &deny);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].contains("requests"));
        assert!(newly_denied(old, old, &deny).is_empty());
        assert!(newly_denied(old, new, &[]).is_empty());
    }

    #[test]
    fn a_lockfile_and_staged_configs_parse() {
        let lock = "version = 3\n\n[[package]]\nname = \"enedi-check\"\nversion = \"0.1.0\"\n";
        assert!(lockfile_parses(lock).is_ok());
        assert!(structured_parses("a.json", "{\"ok\": true}").is_ok());
        assert!(structured_parses("a.json", "{").is_err());
        assert!(structured_parses("a.toml", "name = \"enedi\"\n").is_ok());
        assert!(structured_parses("a.yaml", "name: enedi\n").is_ok());
        assert!(structured_parses("a.yaml", ":\n  - [").is_err());
    }
}
