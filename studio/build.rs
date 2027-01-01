use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=Info.plist");
        println!(
            "cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}",
            manifest.join("Info.plist").display()
        );
    }
    shipped_rules(
        &manifest.join("../engine/rulesets"),
        &out_dir.join("shipped_rules.json"),
    );
}

/// The shipped rulebooks, as one JSON object of file texts by ruleset id.
fn shipped_rules(from: &Path, to: &Path) {
    println!("cargo:rerun-if-changed={}", from.display());
    let mut texts = serde_json::Map::new();
    for entry in fs::read_dir(from).unwrap_or_else(|err| panic!("read {from:?}: {err}")) {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let id = path.file_stem().unwrap().to_str().unwrap().to_string();
            // A Windows checkout may have changed the line ends.
            let text = fs::read_to_string(&path).unwrap().replace('\r', "");
            texts.insert(id, text.into());
        }
    }
    fs::write(to, serde_json::to_string(&texts).unwrap())
        .unwrap_or_else(|err| panic!("write {to:?}: {err}"));
}
