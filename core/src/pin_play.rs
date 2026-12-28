//! Resolve the scenario and ruleset files a pinned campaign must play.
//!
//! Studio stores the pin. Live play loads the kept package copy. A later
//! library update does not change that copy. A missing copy refuses the start.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::packages::{CampaignPin, PackagePin};
use crate::store::Store;

/// Files a live table should load for this campaign.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayPaths {
    pub scenario: PathBuf,
    pub ruleset: Option<PathBuf>,
}

/// Directory Studio keeps for one listing version.
pub fn package_copy_dir(shelf: &Path, listing_key: &str, version: i64) -> PathBuf {
    shelf
        .join("community-packages")
        .join(listing_key.replace(['/', '\\', ':'], "_"))
        .join(version.to_string())
}

/// Catalog copies stay on the live files. A community pin uses the kept copy.
pub fn catalog_pin(pin: &PackagePin) -> bool {
    pin.version <= 0 || pin.listing_key.starts_with("catalog:")
}

/// Load the pin for `campaign_id` and return the files live play must use.
pub fn resolve_pinned_play(
    db: &str,
    campaign_id: &str,
    live_scenario: &Path,
) -> Result<PlayPaths, String> {
    if db.is_empty() || db == ":memory:" {
        return Ok(PlayPaths {
            scenario: live_scenario.to_path_buf(),
            ruleset: None,
        });
    }
    let store = Store::open(db)?;
    let pin = store.load_campaign_package_pin(campaign_id)?;
    store.close().ok();
    match pin {
        Some(pin) => paths_for_pin(&pin, db, live_scenario),
        None => Ok(PlayPaths {
            scenario: live_scenario.to_path_buf(),
            ruleset: None,
        }),
    }
}

/// JSON adapter for the Python host. The host still loads the files.
pub fn pinned_play_paths(request: &str) -> Result<String, String> {
    let value: Value = serde_json::from_str(request).map_err(|err| err.to_string())?;
    let db = value.get("db").and_then(Value::as_str).unwrap_or("");
    let campaign_id = value
        .get("campaign_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let live = value
        .get("scenario")
        .and_then(Value::as_str)
        .ok_or_else(|| "a scenario path is required".to_string())?;
    let paths = resolve_pinned_play(db, campaign_id, Path::new(live))?;
    Ok(json!({
        "ok": true,
        "scenario": paths.scenario.to_string_lossy(),
        "ruleset": paths.ruleset.as_ref().map(|path| path.to_string_lossy()),
    })
    .to_string())
}

fn paths_for_pin(pin: &CampaignPin, db: &str, live_scenario: &Path) -> Result<PlayPaths, String> {
    let shelf = Path::new(db)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let scenario = if catalog_pin(&pin.scenario) {
        live_scenario.to_path_buf()
    } else {
        kept_file(shelf, &pin.scenario)?
    };
    let ruleset = if catalog_pin(&pin.ruleset) {
        None
    } else {
        Some(kept_file(shelf, &pin.ruleset)?)
    };
    Ok(PlayPaths { scenario, ruleset })
}

fn kept_file(shelf: &Path, pin: &PackagePin) -> Result<PathBuf, String> {
    let dir = package_copy_dir(shelf, &pin.listing_key, pin.version);
    let meta_path = dir.join("installed.json");
    let raw = std::fs::read_to_string(&meta_path).map_err(|_| {
        format!(
            "This campaign is pinned to {} version {}, and that copy is missing.",
            pin.item_id, pin.version
        )
    })?;
    let meta: Value = serde_json::from_str(&raw).map_err(|err| err.to_string())?;
    let file = meta
        .get("file")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| {
            format!(
                "This campaign is pinned to {} version {}, and that copy has no file.",
                pin.item_id, pin.version
            )
        })?;
    let path = dir.join(file);
    if !path.is_file() {
        return Err(format!(
            "This campaign is pinned to {} version {}, and that copy is missing.",
            pin.item_id, pin.version
        ));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::{decide_campaign_pin, InstalledPackage};

    fn installed(kind: &str, item_id: &str, version: i64, key: &str) -> InstalledPackage {
        InstalledPackage {
            listing_key: key.into(),
            kind: kind.into(),
            item_id: item_id.into(),
            version,
            sha256: format!("sha-{version}"),
        }
    }

    #[test]
    fn a_missing_pin_keeps_the_live_scenario_file() {
        let paths = resolve_pinned_play(":memory:", "solo", Path::new("mark.yaml")).unwrap();
        assert_eq!(paths.scenario, PathBuf::from("mark.yaml"));
        assert!(paths.ruleset.is_none());
    }

    #[test]
    fn a_community_pin_loads_the_kept_copy_and_refuses_a_missing_copy() {
        let dir = std::env::temp_dir().join(format!(
            "enedi-pin-play-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = dir.join("studio.sqlite");
        let live = dir.join("mark.yaml");
        std::fs::write(&live, "id: table-mark\n").unwrap();
        let copy = package_copy_dir(&dir, "listing/scenario/mark", 2);
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::write(copy.join("mark.yaml"), "id: table-mark\ntitle: Pinned\n").unwrap();
        std::fs::write(
            copy.join("installed.json"),
            r#"{"file":"mark.yaml","kind":"scenario","version":2}"#,
        )
        .unwrap();
        let ruleset = package_copy_dir(&dir, "listing/ruleset/mark", 2);
        std::fs::create_dir_all(&ruleset).unwrap();
        std::fs::write(ruleset.join("table-mark.json"), "{\"procedures\":[]}").unwrap();
        std::fs::write(
            ruleset.join("installed.json"),
            r#"{"file":"table-mark.json","kind":"ruleset","version":2}"#,
        )
        .unwrap();
        let pin = decide_campaign_pin(
            "solo",
            &installed("scenario", "table-mark", 2, "listing/scenario/mark"),
            &installed("ruleset", "table-mark", 2, "listing/ruleset/mark"),
        )
        .unwrap();
        let mut store = Store::open(db.to_str().unwrap()).unwrap();
        store.pin_campaign_packages(&pin).unwrap();
        store.close().ok();
        let paths = resolve_pinned_play(db.to_str().unwrap(), "solo", &live).unwrap();
        assert_eq!(paths.scenario, copy.join("mark.yaml"));
        assert_eq!(paths.ruleset, Some(ruleset.join("table-mark.json")));
        std::fs::remove_file(copy.join("mark.yaml")).unwrap();
        let err = resolve_pinned_play(db.to_str().unwrap(), "solo", &live).unwrap_err();
        assert!(err.contains("missing"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
