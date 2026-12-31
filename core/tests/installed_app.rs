//! The journey of `examples/installed_app.rs` on a folder laid out as the Mac app is.
//! The Studio workflow plays the same journey on the finished Mac and Windows apps.

use std::path::Path;

#[path = "../examples/installed_app.rs"]
mod installed_app;

#[path = "support/content.rs"]
mod content;

fn lay_out(app: &Path) {
    content::shipped(&app.join("Resources/engine"));
    let host = Path::new(env!("CARGO_BIN_EXE_enedi_host"));
    std::fs::create_dir_all(app.join("MacOS")).unwrap();
    std::fs::copy(host, app.join("MacOS").join(host.file_name().unwrap())).unwrap();
}

/// The Windows folder has the same parts beside each other.
#[test]
fn both_layouts_are_found() {
    let root = std::env::temp_dir().join(format!("enedi-layouts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("mac/Contents/MacOS")).unwrap();
    std::fs::create_dir_all(root.join("windows")).unwrap();
    let mac = installed_app::App::at(&root.join("mac"));
    assert!(mac.host.starts_with(root.join("mac/Contents/MacOS")));
    assert_eq!(mac.web, mac.engine.join("studio-web"));
    let windows = installed_app::App::at(&root.join("windows"));
    assert_eq!(windows.engine, root.join("windows/engine"));
    assert_eq!(windows.web, root.join("windows/studio-web"));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_installed_app_plays_from_a_blank_library_to_a_reopened_game() {
    let root = std::env::temp_dir().join(format!("enedi-app-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let app = root.join("app");
    lay_out(&app);
    assert!(!installed_app::contents(&app).is_empty());
    installed_app::journey(&installed_app::App::at(&app), &root);
    std::fs::remove_dir_all(&root).unwrap();
}

/// The check has to see what it is there to see.
#[test]
fn a_package_that_holds_another_language_is_refused() {
    let root = std::env::temp_dir().join(format!("enedi-odd-app-{}", std::process::id()));
    for (name, bytes) in [
        ("Resources/tool.py", &b"import os"[..]),
        ("Resources/helper.js", b"go()"),
        ("Resources/engine/start", b"#!/bin/sh\n"),
        ("MacOS/python3", b"\xcf\xfa\xed\xfe code"),
        (
            "MacOS/enedi_host",
            b"\xcf\xfa\xed\xfe @rpath/Python.framework/Python",
        ),
        ("Frameworks/libpython3.13.dylib", b"\xcf\xfa\xed\xfe"),
    ] {
        let _ = std::fs::remove_dir_all(&root);
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        let checked = std::panic::catch_unwind(|| installed_app::contents(&root));
        assert!(checked.is_err(), "{name} was let through");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// Every optional feature with a stand-in, and the app without any of them. The packages
/// are also tried with the real speech model.
#[test]
fn the_installed_app_uses_a_model_when_it_has_one_and_plays_on_without() {
    let root = std::env::temp_dir().join(format!("enedi-models-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    let app = root.join("app");
    lay_out(&app);
    let speech = enedi_core::desk_voice::INSTALLED;
    let steps = installed_app::providers(&installed_app::App::at(&app), &root, speech, false);
    assert!(steps.len() >= 8, "{steps:?}");
    std::fs::remove_dir_all(&root).unwrap();
}
