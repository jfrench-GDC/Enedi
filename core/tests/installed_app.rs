//! The journey of `examples/installed_app.rs` on a folder laid out as the Mac app is.
//! The Mac workflow plays the same journey on the finished app.

use std::path::Path;

#[path = "../examples/installed_app.rs"]
mod installed_app;

/// What `packaging/content-allowlist.txt` lets into the app.
fn allowed(path: &str, rules: &str) -> bool {
    let rules = rules.lines().map(str::trim);
    rules
        .filter(|rule| !rule.is_empty() && !rule.starts_with('#'))
        .any(|rule| match rule.strip_suffix("**") {
            Some(folder) => path.starts_with(folder),
            None => path == rule,
        })
}

fn lay_out(app: &Path) {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine");
    let rules = include_str!("../../packaging/content-allowlist.txt");
    let mut folders = vec![engine.join("scenarios"), engine.join("rulesets")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let within = path.strip_prefix(&engine).unwrap();
            if allowed(&within.to_string_lossy().replace('\\', "/"), rules) {
                let to = app.join("Resources/engine").join(within);
                std::fs::create_dir_all(to.parent().unwrap()).unwrap();
                std::fs::copy(&path, to).unwrap();
            }
        }
    }
    let host = Path::new(env!("CARGO_BIN_EXE_enedi_host"));
    std::fs::create_dir_all(app.join("MacOS")).unwrap();
    std::fs::copy(host, app.join("MacOS").join(host.file_name().unwrap())).unwrap();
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
