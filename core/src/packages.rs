//! Marketplace package decisions: validation, dependencies, compatibility,
//! library install and rollback, catalogue publication, and campaign pins.
//!
//! Hosts keep zip bytes, files, and HTTP. This module decides. A refused
//! install, upgrade, or rollback leaves the previous pin unchanged.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Package manifest format this build accepts. A missing format is treated as 1
/// so packages written before the field existed still install.
pub const PACKAGE_FORMAT: i64 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dependency {
    pub kind: String,
    pub item_id: String,
    /// Exact package version. `None` means any installed or catalog copy.
    pub version: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub format: i64,
    pub kind: String,
    pub item_id: String,
    pub title: String,
    pub main: String,
    pub version: i64,
    pub ruleset: Option<String>,
    pub dependencies: Vec<Dependency>,
    pub cover: Option<String>,
}

/// A ruleset or scenario already on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Available {
    pub kind: String,
    pub item_id: String,
    /// Package version. Catalog copies use 0.
    pub version: i64,
    pub catalog: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledPackage {
    pub listing_key: String,
    pub kind: String,
    pub item_id: String,
    pub version: i64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackagePin {
    pub kind: String,
    pub item_id: String,
    pub version: i64,
    pub sha256: String,
    pub listing_key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignPin {
    pub campaign_id: String,
    pub scenario: PackagePin,
    pub ruleset: PackagePin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallPlan {
    pub kind: String,
    pub item_id: String,
    pub version: i64,
    pub sha256: String,
    pub keep_previous: bool,
}

fn text_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn parse_dependency(value: &Value) -> Result<Dependency, String> {
    let kind = text_field(value, "kind");
    let item_id = text_field(value, "item_id");
    if kind != "ruleset" && kind != "scenario" {
        return Err("A dependency must name a ruleset or a scenario.".into());
    }
    if item_id.is_empty() {
        return Err("A dependency must name the item it needs.".into());
    }
    let version = match value.get("version") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => {
            let version = n
                .as_i64()
                .ok_or("A dependency version must be a whole number.")?;
            if version < 1 {
                return Err("A dependency version must be 1 or higher.".into());
            }
            Some(version)
        }
        Some(_) => return Err("A dependency version must be a whole number.".into()),
    };
    Ok(Dependency {
        kind,
        item_id,
        version,
    })
}

/// Read `enedi.json`. Missing `format` is format 1. Unknown format is refused.
pub fn parse_manifest(value: &Value) -> Result<Manifest, String> {
    let format = match value.get("format") {
        None | Some(Value::Null) => PACKAGE_FORMAT,
        Some(Value::Number(n)) => n
            .as_i64()
            .ok_or_else(|| "The package format must be a whole number.".to_string())?,
        Some(_) => return Err("The package format must be a whole number.".into()),
    };
    if format != PACKAGE_FORMAT {
        return Err(format!(
            "This package uses format {format}. This build accepts format {PACKAGE_FORMAT}."
        ));
    }
    let kind = text_field(value, "kind");
    if kind != "scenario" && kind != "ruleset" {
        return Err("The package must be a scenario or a rule set.".into());
    }
    let item_id = text_field(value, "item_id");
    if item_id.is_empty() {
        return Err("The package names no item.".into());
    }
    let main = text_field(value, "main");
    if main.is_empty() {
        return Err("The package has no manifest.".into());
    }
    let version = match value.get("version") {
        None | Some(Value::Null) => 1,
        Some(Value::Number(n)) => n
            .as_i64()
            .filter(|v| *v >= 1)
            .ok_or_else(|| "The package version must be 1 or higher.".to_string())?,
        Some(_) => return Err("The package version must be a whole number.".into()),
    };
    let mut dependencies = Vec::new();
    if let Some(rows) = value.get("dependencies") {
        let rows = rows
            .as_array()
            .ok_or_else(|| "Package dependencies must be a list.".to_string())?;
        for row in rows {
            dependencies.push(parse_dependency(row)?);
        }
    }
    let ruleset = {
        let named = text_field(value, "ruleset");
        if named.is_empty() {
            None
        } else {
            Some(named)
        }
    };
    if kind == "scenario" {
        if let Some(ruleset) = &ruleset {
            let already = dependencies
                .iter()
                .any(|dep| dep.kind == "ruleset" && dep.item_id == *ruleset);
            if !already {
                dependencies.push(Dependency {
                    kind: "ruleset".into(),
                    item_id: ruleset.clone(),
                    version: None,
                });
            }
        }
    }
    let cover = {
        let named = text_field(value, "cover");
        if named.is_empty() {
            None
        } else {
            Some(named)
        }
    };
    Ok(Manifest {
        format,
        kind,
        item_id,
        title: text_field(value, "title"),
        main,
        version,
        ruleset,
        dependencies,
        cover,
    })
}

pub fn check_compatibility(manifest: &Manifest) -> Result<(), String> {
    if manifest.format != PACKAGE_FORMAT {
        return Err(format!(
            "This package uses format {}. This build accepts format {PACKAGE_FORMAT}.",
            manifest.format
        ));
    }
    if manifest.kind != "scenario" && manifest.kind != "ruleset" {
        return Err("The package must be a scenario or a rule set.".into());
    }
    Ok(())
}

fn available_match<'a>(dep: &Dependency, available: &'a [Available]) -> Option<&'a Available> {
    available.iter().find(|row| {
        if row.kind != dep.kind || row.item_id != dep.item_id {
            return false;
        }
        match dep.version {
            None => true,
            Some(wanted) => !row.catalog && row.version == wanted,
        }
    })
}

/// Every declared dependency must already be on this machine.
pub fn check_dependencies(manifest: &Manifest, available: &[Available]) -> Result<(), String> {
    for dep in &manifest.dependencies {
        if available_match(dep, available).is_none() {
            let named = match dep.version {
                Some(version) => format!("{} {} version {version}", dep.kind, dep.item_id),
                None => format!("{} {}", dep.kind, dep.item_id),
            };
            return Err(format!(
                "This package needs {named}. Install that first, then try again."
            ));
        }
    }
    Ok(())
}

/// Decide whether a library install or update may proceed.
///
/// A refused decision does not describe a write. The caller leaves the previous
/// install alone.
pub fn decide_install(
    manifest: &Manifest,
    sha256: &str,
    current: Option<&InstalledPackage>,
    available: &[Available],
) -> Result<InstallPlan, String> {
    check_compatibility(manifest)?;
    check_dependencies(manifest, available)?;
    if sha256.trim().is_empty() {
        return Err("The package has no checksum.".into());
    }
    if let Some(current) = current {
        if current.kind != manifest.kind || current.item_id != manifest.item_id {
            return Err("That install belongs to a different item.".into());
        }
        if manifest.version < current.version {
            return Err(
                "That package is older than the copy in your library. Roll back to keep the earlier version."
                    .into(),
            );
        }
    }
    Ok(InstallPlan {
        kind: manifest.kind.clone(),
        item_id: manifest.item_id.clone(),
        version: manifest.version,
        sha256: sha256.to_string(),
        keep_previous: current.is_some(),
    })
}

/// Restore the previous library copy. Missing previous copy is refused.
pub fn decide_library_rollback(
    current: Option<&InstalledPackage>,
    previous: Option<&InstalledPackage>,
) -> Result<InstalledPackage, String> {
    let current = current.ok_or_else(|| "Nothing from this listing is installed.".to_string())?;
    let previous = previous
        .ok_or_else(|| "There is no earlier copy of this package to restore.".to_string())?;
    if previous.listing_key != current.listing_key {
        return Err("That earlier copy belongs to a different listing.".into());
    }
    if previous.version >= current.version && previous.sha256 == current.sha256 {
        return Err("The library already holds that copy.".into());
    }
    Ok(previous.clone())
}

/// Newest approved version is the published listing. Older approved versions
/// stay retrievable by submission id so a pinned campaign can still fetch them.
pub fn decide_publication(approved_versions: &[i64]) -> Result<i64, String> {
    approved_versions
        .iter()
        .copied()
        .filter(|version| *version >= 1)
        .max()
        .ok_or_else(|| "No approved version is available to publish.".to_string())
}

pub fn pin_from_install(row: &InstalledPackage) -> PackagePin {
    PackagePin {
        kind: row.kind.clone(),
        item_id: row.item_id.clone(),
        version: row.version,
        sha256: row.sha256.clone(),
        listing_key: row.listing_key.clone(),
    }
}

/// Pin a campaign to the installed scenario and ruleset versions.
pub fn decide_campaign_pin(
    campaign_id: &str,
    scenario: &InstalledPackage,
    ruleset: &InstalledPackage,
) -> Result<CampaignPin, String> {
    if campaign_id.trim().is_empty() {
        return Err("A campaign pin needs a campaign.".into());
    }
    if scenario.kind != "scenario" {
        return Err("A campaign pins a scenario package.".into());
    }
    if ruleset.kind != "ruleset" {
        return Err("A campaign pins a rule set package.".into());
    }
    Ok(CampaignPin {
        campaign_id: campaign_id.to_string(),
        scenario: pin_from_install(scenario),
        ruleset: pin_from_install(ruleset),
    })
}

/// Intentional campaign upgrade. `intentional` must be true. A refused upgrade
/// returns an error and the caller keeps the current pin.
pub fn decide_campaign_upgrade(
    current: &CampaignPin,
    scenario: &InstalledPackage,
    ruleset: &InstalledPackage,
    available: &[Available],
    scenario_manifest: &Manifest,
    intentional: bool,
) -> Result<CampaignPin, String> {
    if !intentional {
        return Err("Upgrade this campaign only when you choose to.".into());
    }
    check_compatibility(scenario_manifest)?;
    check_dependencies(scenario_manifest, available)?;
    if scenario.kind != "scenario" || ruleset.kind != "ruleset" {
        return Err("An upgrade needs the installed scenario and rule set.".into());
    }
    if scenario.item_id != current.scenario.item_id {
        return Err("That package is a different scenario.".into());
    }
    if scenario.version < current.scenario.version || ruleset.version < current.ruleset.version {
        return Err("That copy is older than the version this campaign already uses.".into());
    }
    if scenario.version == current.scenario.version
        && ruleset.version == current.ruleset.version
        && scenario.sha256 == current.scenario.sha256
        && ruleset.sha256 == current.ruleset.sha256
    {
        return Err("This campaign already uses those versions.".into());
    }
    Ok(CampaignPin {
        campaign_id: current.campaign_id.clone(),
        scenario: pin_from_install(scenario),
        ruleset: pin_from_install(ruleset),
    })
}

/// Restore the previous campaign pin. A missing previous pin is refused.
pub fn decide_campaign_rollback(
    current: &CampaignPin,
    previous: Option<&CampaignPin>,
) -> Result<CampaignPin, String> {
    let previous = previous
        .ok_or_else(|| "This campaign has no earlier package versions to restore.".to_string())?;
    if previous.campaign_id != current.campaign_id {
        return Err("That earlier pin belongs to a different campaign.".into());
    }
    Ok(previous.clone())
}

/// True when play should keep using the pinned versions even if the library
/// has moved on.
pub fn campaign_holds_pin(pin: &CampaignPin, library: &InstalledPackage) -> bool {
    let pinned = if library.kind == "scenario" {
        &pin.scenario
    } else {
        &pin.ruleset
    };
    pinned.item_id == library.item_id && pinned.version != library.version
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scenario_manifest(version: i64, ruleset: &str) -> Manifest {
        parse_manifest(&json!({
            "format": 1,
            "kind": "scenario",
            "item_id": "fog-chapel",
            "title": "Fog Chapel",
            "main": "fog.yaml",
            "version": version,
            "ruleset": ruleset,
            "dependencies": [{ "kind": "ruleset", "item_id": ruleset, "version": 2 }]
        }))
        .unwrap()
    }

    fn installed(kind: &str, item_id: &str, version: i64, sha: &str) -> InstalledPackage {
        InstalledPackage {
            listing_key: format!("{kind}:{item_id}"),
            kind: kind.into(),
            item_id: item_id.into(),
            version,
            sha256: sha.into(),
        }
    }

    fn catalog_ruleset(id: &str) -> Available {
        Available {
            kind: "ruleset".into(),
            item_id: id.into(),
            version: 0,
            catalog: true,
        }
    }

    fn packaged_ruleset(id: &str, version: i64) -> Available {
        Available {
            kind: "ruleset".into(),
            item_id: id.into(),
            version,
            catalog: false,
        }
    }

    #[test]
    fn missing_format_is_format_one_and_unknown_format_is_refused() {
        let missing = parse_manifest(&json!({
            "kind": "scenario",
            "item_id": "fog",
            "main": "fog.yaml"
        }))
        .unwrap();
        assert_eq!(missing.format, 1);
        let err = parse_manifest(&json!({
            "format": 9,
            "kind": "scenario",
            "item_id": "fog",
            "main": "fog.yaml"
        }))
        .unwrap_err();
        assert!(err.contains("format 9"), "{err}");
    }

    #[test]
    fn scenario_ruleset_becomes_a_dependency_declaration() {
        let manifest = parse_manifest(&json!({
            "kind": "scenario",
            "item_id": "fog",
            "main": "fog.yaml",
            "ruleset": "harbour"
        }))
        .unwrap();
        assert_eq!(
            manifest.dependencies,
            vec![Dependency {
                kind: "ruleset".into(),
                item_id: "harbour".into(),
                version: None
            }]
        );
    }

    #[test]
    fn a_missing_dependency_refuses_install_and_names_the_repair() {
        let manifest = scenario_manifest(1, "harbour");
        let err = decide_install(&manifest, "abc", None, &[]).unwrap_err();
        assert!(err.contains("harbour"), "{err}");
        assert!(err.contains("Install that first"), "{err}");
    }

    #[test]
    fn catalog_ruleset_satisfies_an_unversioned_dependency() {
        let manifest = parse_manifest(&json!({
            "kind": "scenario",
            "item_id": "fog",
            "main": "fog.yaml",
            "ruleset": "harbour"
        }))
        .unwrap();
        decide_install(&manifest, "abc", None, &[catalog_ruleset("harbour")]).unwrap();
        let pinned = scenario_manifest(1, "harbour");
        decide_install(&pinned, "abc", None, &[packaged_ruleset("harbour", 2)]).unwrap();
        let err =
            decide_install(&pinned, "abc", None, &[packaged_ruleset("harbour", 1)]).unwrap_err();
        assert!(err.contains("version 2"), "{err}");
    }

    #[test]
    fn a_refused_downgrade_does_not_plan_an_install() {
        let manifest = scenario_manifest(1, "harbour");
        let current = installed("scenario", "fog-chapel", 3, "old");
        let err = decide_install(
            &manifest,
            "new",
            Some(&current),
            &[packaged_ruleset("harbour", 2)],
        )
        .unwrap_err();
        assert!(err.contains("older"), "{err}");
    }

    #[test]
    fn library_rollback_restores_the_previous_copy() {
        let current = installed("scenario", "fog-chapel", 3, "new");
        let previous = installed("scenario", "fog-chapel", 2, "old");
        let restored = decide_library_rollback(Some(&current), Some(&previous)).unwrap();
        assert_eq!(restored.version, 2);
        assert_eq!(restored.sha256, "old");
        let err = decide_library_rollback(Some(&current), None).unwrap_err();
        assert!(err.contains("no earlier copy"), "{err}");
    }

    #[test]
    fn publication_picks_the_newest_approved_version() {
        assert_eq!(decide_publication(&[1, 4, 2]).unwrap(), 4);
        assert!(decide_publication(&[]).is_err());
    }

    #[test]
    fn campaign_pin_stays_when_the_library_updates() {
        let scenario = installed("scenario", "fog-chapel", 2, "s2");
        let ruleset = installed("ruleset", "harbour", 2, "r2");
        let pin = decide_campaign_pin("camp-1", &scenario, &ruleset).unwrap();
        let newer = installed("scenario", "fog-chapel", 3, "s3");
        assert!(campaign_holds_pin(&pin, &newer));
        assert_eq!(pin.scenario.version, 2);
    }

    #[test]
    fn campaign_upgrade_requires_intent_and_a_refused_upgrade_keeps_the_pin() {
        let scenario = installed("scenario", "fog-chapel", 2, "s2");
        let ruleset = installed("ruleset", "harbour", 2, "r2");
        let pin = decide_campaign_pin("camp-1", &scenario, &ruleset).unwrap();
        let next_scenario = installed("scenario", "fog-chapel", 3, "s3");
        let next_ruleset = installed("ruleset", "harbour", 2, "r2");
        let manifest = scenario_manifest(3, "harbour");
        let available = [packaged_ruleset("harbour", 2)];
        let err = decide_campaign_upgrade(
            &pin,
            &next_scenario,
            &next_ruleset,
            &available,
            &manifest,
            false,
        )
        .unwrap_err();
        assert!(err.contains("choose"), "{err}");
        let upgraded = decide_campaign_upgrade(
            &pin,
            &next_scenario,
            &next_ruleset,
            &available,
            &manifest,
            true,
        )
        .unwrap();
        assert_eq!(upgraded.scenario.version, 3);
        let missing =
            decide_campaign_upgrade(&pin, &next_scenario, &next_ruleset, &[], &manifest, true)
                .unwrap_err();
        assert!(missing.contains("harbour"), "{missing}");
        assert_eq!(pin.scenario.version, 2);
    }

    #[test]
    fn campaign_rollback_restores_the_previous_pin() {
        let first = decide_campaign_pin(
            "camp-1",
            &installed("scenario", "fog-chapel", 2, "s2"),
            &installed("ruleset", "harbour", 2, "r2"),
        )
        .unwrap();
        let second = decide_campaign_pin(
            "camp-1",
            &installed("scenario", "fog-chapel", 3, "s3"),
            &installed("ruleset", "harbour", 2, "r2"),
        )
        .unwrap();
        let restored = decide_campaign_rollback(&second, Some(&first)).unwrap();
        assert_eq!(restored.scenario.version, 2);
        assert!(decide_campaign_rollback(&second, None).is_err());
    }
}
