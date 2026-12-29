//! Requirement 28: rules saved from any client land in the host's own files.

use enedi_core::rules_file::{remove, save, shelf, CHANGED};
use serde_json::json;

#[test]
fn requirement_28_a_ruleset_is_saved_once_and_a_stale_page_is_refused() {
    let dir = std::env::temp_dir().join(format!("enedi-rules-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rules = |name: &str| json!({"id": "tide", "name": name}).to_string();
    let first = save(&dir, &json!({"id": "tide", "text": rules("Tide")})).unwrap();
    assert_eq!(shelf(&dir)["overlays"]["tide"], json!(rules("Tide")));

    let edit = json!({"id": "tide", "text": rules("Ebb"), "revision": first["revision"]});
    let second = save(&dir, &edit).unwrap();
    assert_eq!(save(&dir, &edit).unwrap_err(), CHANGED);
    assert_eq!(remove(&dir, &edit).unwrap_err(), CHANGED);
    for (id, text) in [
        ("../tide", rules("Out")),
        ("Tide", rules("Out")),
        ("flood", rules("Another id")),
        ("flood", "[]".to_string()),
        ("flood", "{".to_string()),
    ] {
        assert!(
            save(&dir, &json!({"id": id, "text": text})).is_err(),
            "{id}"
        );
    }
    assert_eq!(shelf(&dir), json!({"overlays": {"tide": rules("Ebb")}}));
    remove(&dir, &json!({"id": "tide", "revision": second["revision"]})).unwrap();
    assert_eq!(shelf(&dir), json!({"overlays": {}}));
    std::fs::remove_dir_all(&dir).unwrap();
}
