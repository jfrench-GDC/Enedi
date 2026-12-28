//! Requirement 28: a page changes the files beside a scenario, and only those.

use enedi_core::asset_file::{copy, find, index, part, remove, save};
use enedi_core::scenario_file;
use serde_json::json;

#[test]
fn requirement_28_a_page_changes_only_files_beside_a_scenario() {
    let dir = std::env::temp_dir().join(format!("enedi-asset-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("quay.yaml"), "id: quay\n").unwrap();
    std::fs::write(dir.join("secret.png"), "outside the shelves").unwrap();

    save(&dir, "quay.audio/bell.mp3", b"ding").unwrap();
    let points = br#"{"start": 0.25}"#;
    save(&dir, "quay.audio/bell.loop.json", points).unwrap();
    save(&dir, "library.art/pier.png", b"pier").unwrap();
    let pier = json!({"from": "library.art/pier.png", "to": "quay.art/pier.png"});
    copy(&dir, &pier).unwrap();
    let before = index(&dir);
    let names: Vec<&String> = before["files"].as_object().unwrap().keys().collect();
    assert_eq!(names.len(), 4, "{names:?}");
    assert_eq!(
        before["notes"]["quay.audio/bell.loop.json"],
        json!(String::from_utf8_lossy(points))
    );
    save(&dir, "quay.art/pier.png", b"new pier").unwrap();
    assert_ne!(
        index(&dir)["files"]["quay.art/pier.png"],
        before["files"]["quay.art/pier.png"]
    );

    for path in [
        "secret.png",
        "../quay.yaml",
        "quay.art/../../out.png",
        "quay.art/.hidden.png",
        "quay.art/run.svg",
        "quay.art/rulesets/pier.png",
        "quay.audio/bell.exe",
        "quay.yaml/pier.png",
        "quay.other/pier.png",
        "quay.art/two words.png",
        "gone.art/pier.png",
        "",
    ] {
        assert!(save(&dir, path, b"x").is_err(), "{path}");
        assert!(find(&dir, path).is_err(), "{path}");
    }
    assert!(save(&dir, "quay.audio/bell.loop.json", b"{").is_err());
    assert!(save(&dir, "quay.art/empty.png", b"").is_err());

    remove(&dir, &json!({"path": "quay.audio/bell.mp3"})).unwrap();
    assert!(!dir.join("quay.audio/bell.loop.json").exists());
    assert!(remove(&dir, &json!({"path": "quay.audio/bell.mp3"})).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn requirement_28_a_link_out_of_the_library_is_not_served() {
    let dir = std::env::temp_dir().join(format!("enedi-asset-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scenarios/quay.art")).unwrap();
    std::fs::write(dir.join("private.png"), "mine").unwrap();
    let root = dir.join("scenarios");
    std::os::unix::fs::symlink(dir.join("private.png"), root.join("quay.art/pier.png")).unwrap();
    assert!(find(&root, "quay.art/pier.png").is_err());
    assert_eq!(index(&root)["files"], json!({}));
    std::fs::write(root.join("quay.yaml"), "id: quay\n").unwrap();
    std::os::unix::fs::symlink(&dir, root.join("quay.icons")).unwrap();
    assert!(save(&root, "quay.icons/private.png", b"yours").is_err());
    assert_eq!(
        std::fs::read_to_string(dir.join("private.png")).unwrap(),
        "mine"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn requirement_28_a_scenario_changed_since_it_was_read_is_not_removed() {
    let dir = std::env::temp_dir().join(format!("enedi-scenario-remove-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("quay.yaml");
    std::fs::write(&path, "id: quay\n").unwrap();
    let held = scenario_file::read(&path).unwrap().revision();
    std::fs::write(&path, "id: quay\ntitle: Pier\n").unwrap();
    let stale = json!({"file": "quay.yaml", "revision": held});
    assert_eq!(
        scenario_file::remove(&dir, &stale).unwrap_err(),
        scenario_file::CHANGED
    );
    assert!(scenario_file::remove(&dir, &json!({"file": "quay.yaml"})).is_err());
    let now = scenario_file::read(&path).unwrap().revision();
    scenario_file::remove(&dir, &json!({"file": "quay.yaml", "revision": now})).unwrap();
    assert!(!path.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn requirement_28_a_player_can_seek_inside_a_sound() {
    let dir = std::env::temp_dir().join(format!("enedi-asset-part-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    save(&dir, "library.audio/bell.mp3", b"0123456789").unwrap();
    save(&dir, "library.docs/note.html", b"<script>").unwrap();
    let ask = |range: &str| {
        let part = part(&dir, "library.audio/bell.mp3", range).unwrap();
        let named = part
            .headers
            .iter()
            .find(|(name, _)| name == "Content-Range");
        (
            part.status,
            String::from_utf8(part.body).unwrap(),
            named.map(|(_, value)| value.clone()).unwrap_or_default(),
        )
    };
    let whole = || (200, "0123456789".to_string(), String::new());
    assert_eq!(ask(""), whole());
    assert_eq!(ask("bytes=soon"), whole());
    assert_eq!(ask("bytes=2-4"), (206, "234".into(), "bytes 2-4/10".into()));
    assert_eq!(ask("bytes=7-"), (206, "789".into(), "bytes 7-9/10".into()));
    assert_eq!(ask("bytes=-2"), (206, "89".into(), "bytes 8-9/10".into()));
    assert_eq!(ask("bytes=8-99"), (206, "89".into(), "bytes 8-9/10".into()));
    assert_eq!(ask("bytes=10-"), (416, String::new(), "bytes */10".into()));

    let paper = part(&dir, "library.docs/note.html", "").unwrap();
    assert_eq!(paper.content_type, "application/octet-stream");
    assert!(paper
        .headers
        .contains(&("Content-Disposition".into(), "attachment".into())));
    std::fs::remove_dir_all(&dir).unwrap();
}
