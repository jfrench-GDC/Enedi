use std::env;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let engine_dir = manifest.join("../engine");
    let script = manifest.join("build_catalog.py");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let out = out_dir.join("rules.json");
    let runtime = out_dir.join("catalog_runtime.json");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=Info.plist");
        println!(
            "cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}",
            manifest.join("Info.plist").display()
        );
    }
    println!("cargo:rerun-if-changed=build_catalog.py");
    println!("cargo:rerun-if-changed=../engine/dmcore/book.py");
    println!("cargo:rerun-if-changed=../engine/dmcore/systems.py");
    println!("cargo:rerun-if-changed=../engine/dmcore/kit.py");
    println!("cargo:rerun-if-changed=../engine/dmcore/guides.py");
    println!("cargo:rerun-if-changed=../engine/dmcore/rulings.py");
    println!("cargo:rerun-if-changed=../engine/dmcore/procedures.py");
    println!("cargo:rerun-if-changed=../engine/dmcore/procedure_sets.py");
    println!("cargo:rerun-if-changed=../engine/rulesets");

    let python = python_program();
    let output = Command::new(&python)
        .arg(&script)
        .env("PYTHONPATH", &engine_dir)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .output()
        .unwrap_or_else(|err| panic!("{python} failed to start: {err}"));
    if !output.status.success() {
        panic!(
            "rules catalog failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::write(&out, &output.stdout).unwrap_or_else(|err| panic!("write {out:?}: {err}"));
    let dumped = Command::new(&python)
        .arg(&script)
        .arg("--runtime-dump")
        .env("PYTHONPATH", &engine_dir)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .output()
        .unwrap_or_else(|err| panic!("{python} failed to start: {err}"));
    if !dumped.status.success() {
        panic!(
            "rules runtime dump failed:\n{}",
            String::from_utf8_lossy(&dumped.stderr)
        );
    }
    std::fs::write(&runtime, &dumped.stdout)
        .unwrap_or_else(|err| panic!("write {runtime:?}: {err}"));
}

fn python_program() -> String {
    let candidates: &[&str] = if cfg!(windows) {
        &["py", "python", "python3"]
    } else {
        &["python3", "python"]
    };
    for candidate in candidates {
        let ok = Command::new(candidate)
            .args([
                "-c",
                "import sys; raise SystemExit(0 if sys.version_info[0] >= 3 else 1)",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if ok {
            return (*candidate).to_string();
        }
    }
    candidates[0].to_string()
}
