use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let prototype = manifest.join("../prototype");
    let script = manifest.join("build_catalog.py");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap()).join("rules.json");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=Info.plist");
        println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}", manifest.join("Info.plist").display());
    }
    println!("cargo:rerun-if-changed=build_catalog.py");
    println!("cargo:rerun-if-changed=../prototype/dmcore/book.py");
    println!("cargo:rerun-if-changed=../prototype/dmcore/systems.py");
    println!("cargo:rerun-if-changed=../prototype/dmcore/kit.py");
    println!("cargo:rerun-if-changed=../prototype/dmcore/guides.py");
    println!("cargo:rerun-if-changed=../prototype/dmcore/rulings.py");
    println!("cargo:rerun-if-changed=../prototype/rulesets");

    let output = Command::new("python3")
        .arg(&script)
        .env("PYTHONPATH", &prototype)
        .output()
        .unwrap_or_else(|err| panic!("python3 failed to start: {err}"));
    if !output.status.success() {
        panic!(
            "rules catalog failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::write(&out, &output.stdout).unwrap_or_else(|err| panic!("write {out:?}: {err}"));
}
