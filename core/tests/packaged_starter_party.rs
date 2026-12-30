//! Packaged Studio ships rulesets from the distribution allowlist. Blank create
//! and pack commit must still read an authored starter party from that layout.

use enedi_core::content::import_scenario;
use enedi_core::pack_launch::{commit_pack, create_scenario, scan_pack};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("core lives in the repository")
        .to_path_buf()
}

fn allowlisted(rel: &str, patterns: &[String]) -> bool {
    patterns
        .iter()
        .any(|pattern| glob_match(rel, pattern) || glob_match(rel, &pattern.replace("/**", "/*")))
}

fn glob_match(text: &str, pattern: &str) -> bool {
    glob_match_bytes(text.as_bytes(), pattern.as_bytes())
}

fn glob_match_bytes(text: &[u8], pattern: &[u8]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some((b'*', rest)) => {
            glob_match_bytes(text, rest)
                || (!text.is_empty() && glob_match_bytes(&text[1..], pattern))
        }
        Some((b'?', rest)) => !text.is_empty() && glob_match_bytes(&text[1..], rest),
        Some((byte, rest)) => text.first() == Some(byte) && glob_match_bytes(&text[1..], rest),
    }
}

fn copy_packaged_rulesets(engine: &Path, dest: &Path, patterns: &[String]) {
    fn walk(root: &Path, dir: &Path, dest: &Path, patterns: &[String]) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, dest, patterns);
                continue;
            }
            if !path.is_file() {
                continue;
            }
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if name.starts_with('.') {
                continue;
            }
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            let rel = rel.to_string_lossy().replace('\\', "/");
            if allowlisted(&rel, patterns) {
                let target = dest.join(&rel);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).unwrap();
                }
                fs::copy(&path, target).unwrap();
            }
        }
    }
    walk(engine, &engine.join("rulesets"), dest, patterns);
}

fn sheet_from_yaml(path: &Path) -> Value {
    let text = fs::read_to_string(path).unwrap();
    let imported: Value = serde_json::from_str(&import_scenario(&text)).unwrap();
    assert_eq!(imported["ok"], true, "{imported}");
    imported["document"]["party"][0].clone()
}

#[test]
fn packaged_ruleset_layout_keeps_the_authored_starter_party() {
    let repo = repo_root();
    let engine = repo.join("engine");
    let allowlist = fs::read_to_string(repo.join("packaging/content-allowlist.txt")).unwrap();
    let patterns: Vec<String> = allowlist
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_string)
        .collect();

    let root = std::env::temp_dir().join(format!("enedi-packaged-starter-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let packaged = root.join("engine");
    let rulesets = packaged.join("rulesets");
    let scenarios = packaged.join("scenarios");
    fs::create_dir_all(&rulesets).unwrap();
    fs::create_dir_all(&scenarios).unwrap();
    copy_packaged_rulesets(&engine, &packaged, &patterns);

    assert!(
        rulesets.join("dicebound.json").is_file(),
        "packaged Studio must ship the rulebook the table plays from"
    );
    let starter_path = rulesets.join("starters").join("dicebound.json");
    assert!(
        starter_path.is_file(),
        "packaged Studio must ship the authored starter party"
    );
    let starter: Value = serde_json::from_str(&fs::read_to_string(&starter_path).unwrap()).unwrap();
    let ruleset = starter["id"]
        .as_str()
        .expect("starter party names its ruleset");

    let created: Value = serde_json::from_str(&create_scenario(
        scenarios.to_str().unwrap(),
        "packaged-blank",
        "Packaged Blank",
        ruleset,
        rulesets.to_str().unwrap(),
    ))
    .unwrap();
    assert_eq!(created["ok"], true, "{created}");
    let created_sheet = sheet_from_yaml(&scenarios.join("packaged-blank.yaml"));
    assert_eq!(created_sheet["hp"], 12);
    assert_eq!(created_sheet["sanity"], 13);
    assert_eq!(created_sheet["dice"].as_array().map(Vec::len), Some(4));

    let pack = root.join("pack");
    fs::create_dir_all(&pack).unwrap();
    fs::write(pack.join("brief.txt"), "Lantern Ferry\nA cold wind.").unwrap();
    let staging = root.join("pack-import");
    fs::create_dir_all(&staging).unwrap();
    let scanned: Value = serde_json::from_str(&scan_pack(
        &json!({
            "staging_root": staging,
            "local_path": pack,
            "ruleset": ruleset,
            "provider": "scripted",
            "rulesets_dir": rulesets,
        })
        .to_string(),
    ))
    .unwrap();
    assert_eq!(scanned["ok"], true, "{scanned}");
    let committed: Value = serde_json::from_str(&commit_pack(
        &json!({
            "staging_root": staging,
            "scenarios_dir": scenarios,
            "rulesets_dir": rulesets,
            "session": scanned["session"],
            "queue": scanned["queue"],
        })
        .to_string(),
    ))
    .unwrap();
    assert_eq!(committed["ok"], true, "{committed}");
    let committed_sheet = sheet_from_yaml(Path::new(committed["path"].as_str().unwrap()));
    assert_eq!(committed_sheet["hp"], 12);
    assert_eq!(committed_sheet["sanity"], 13);
    assert_eq!(committed_sheet["dice"].as_array().map(Vec::len), Some(4));

    let _ = fs::remove_dir_all(&root);
}
