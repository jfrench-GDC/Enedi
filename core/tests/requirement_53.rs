//! Requirement 53: marketplace packaging, listings, pins, rollback, and upgrades.

use enedi_core::packages::{
    check_compatibility, check_dependencies, decide_campaign_pin, decide_campaign_rollback,
    decide_campaign_upgrade, decide_install, decide_library_rollback, decide_publication,
    parse_manifest, Available, InstalledPackage,
};
use serde_json::json;
use std::fs;
use std::path::PathBuf;

fn installed(kind: &str, item_id: &str, version: i64, sha256: &str) -> InstalledPackage {
    InstalledPackage {
        listing_key: format!("listing/{kind}/{item_id}"),
        kind: kind.into(),
        item_id: item_id.into(),
        version,
        sha256: sha256.into(),
    }
}

fn packaged(kind: &str, item_id: &str, version: i64) -> Available {
    Available {
        kind: kind.into(),
        item_id: item_id.into(),
        version,
        catalog: false,
    }
}

#[test]
fn requirement_53_packages_listings_pins_rollback_and_intentional_upgrades() {
    let ruleset = parse_manifest(&json!({
        "format": 1,
        "kind": "ruleset",
        "item_id": "harbour",
        "title": "Harbour",
        "main": "harbour.json",
        "version": 2
    }))
    .expect("ruleset package");
    assert_eq!(ruleset.kind, "ruleset");
    check_compatibility(&ruleset).expect("ruleset format");

    let scenario = parse_manifest(&json!({
        "format": 1,
        "kind": "scenario",
        "item_id": "fog-chapel",
        "title": "Fog Chapel",
        "main": "fog.yaml",
        "version": 2,
        "ruleset": "harbour",
        "dependencies": [{ "kind": "ruleset", "item_id": "harbour", "version": 2 }]
    }))
    .expect("scenario package");
    assert_eq!(scenario.kind, "scenario");
    assert!(scenario
        .dependencies
        .iter()
        .any(|dep| dep.kind == "ruleset" && dep.item_id == "harbour"));
    check_compatibility(&scenario).expect("scenario format");

    let unknown = parse_manifest(&json!({
        "format": 9,
        "kind": "scenario",
        "item_id": "fog-chapel",
        "main": "fog.yaml"
    }))
    .expect_err("unknown format");
    assert!(unknown.contains("format 9"), "{unknown}");

    let missing = decide_install(&scenario, "s2", None, &[]).expect_err("missing dependency");
    assert!(missing.contains("harbour"), "{missing}");
    check_dependencies(&scenario, &[packaged("ruleset", "harbour", 2)]).expect("compatible");
    decide_install(&scenario, "s2", None, &[packaged("ruleset", "harbour", 2)]).expect("install");

    let current = installed("scenario", "fog-chapel", 2, "s2");
    let refused = decide_install(
        &parse_manifest(&json!({
            "kind": "scenario",
            "item_id": "fog-chapel",
            "main": "fog.yaml",
            "version": 1,
            "ruleset": "harbour"
        }))
        .unwrap(),
        "s1",
        Some(&current),
        &[packaged("ruleset", "harbour", 2)],
    )
    .expect_err("downgrade");
    assert!(refused.contains("older"), "{refused}");
    decide_install(
        &parse_manifest(&json!({
            "kind": "scenario",
            "item_id": "fog-chapel",
            "main": "fog.yaml",
            "version": 3,
            "ruleset": "harbour"
        }))
        .unwrap(),
        "s3",
        Some(&current),
        &[packaged("ruleset", "harbour", 2)],
    )
    .expect("version update");

    assert_eq!(decide_publication(&[1, 4, 2]).unwrap(), 4);
    let listings = fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../platform/accounts_store.sql"),
    )
    .expect("listings schema");
    assert!(
        listings.contains("where s.status = 'approved' and s.published"),
        "public listings read the published row"
    );

    let pin = decide_campaign_pin(
        "camp-53",
        &installed("scenario", "fog-chapel", 2, "s2"),
        &installed("ruleset", "harbour", 2, "r2"),
    )
    .expect("pin");
    assert_eq!(pin.scenario.version, 2);
    let newer = installed("scenario", "fog-chapel", 3, "s3");
    assert_eq!(pin.scenario.sha256, "s2");
    assert_ne!(newer.version, pin.scenario.version);

    let silent = decide_campaign_upgrade(
        &pin,
        &newer,
        &installed("ruleset", "harbour", 2, "r2"),
        &[packaged("ruleset", "harbour", 2)],
        &parse_manifest(&json!({
            "kind": "scenario",
            "item_id": "fog-chapel",
            "main": "fog.yaml",
            "version": 3,
            "ruleset": "harbour"
        }))
        .unwrap(),
        false,
    )
    .expect_err("upgrade needs intent");
    assert!(silent.contains("choose"), "{silent}");
    let upgraded = decide_campaign_upgrade(
        &pin,
        &newer,
        &installed("ruleset", "harbour", 2, "r2"),
        &[packaged("ruleset", "harbour", 2)],
        &parse_manifest(&json!({
            "kind": "scenario",
            "item_id": "fog-chapel",
            "main": "fog.yaml",
            "version": 3,
            "ruleset": "harbour"
        }))
        .unwrap(),
        true,
    )
    .expect("intentional upgrade");
    assert_eq!(upgraded.scenario.version, 3);
    assert_eq!(pin.scenario.version, 2);

    let restored = decide_campaign_rollback(&upgraded, Some(&pin)).expect("campaign rollback");
    assert_eq!(restored.scenario.version, 2);
    let library = decide_library_rollback(
        Some(&installed("scenario", "fog-chapel", 3, "s3")),
        Some(&installed("scenario", "fog-chapel", 2, "s2")),
    )
    .expect("library rollback");
    assert_eq!(library.version, 2);
}
