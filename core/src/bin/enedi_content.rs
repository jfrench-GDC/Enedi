//! Scenario and pack files from a terminal, through the same readers and writers
//! as Studio, its browser build and the table host.
//!
//! Each command prints one JSON report. A refusal prints its reasons in that
//! report and exits with 1.

use std::io::Read;
use std::path::Path;

use enedi_core::{pack_launch, scenario_edit, scenario_file};
use serde_json::{json, Value};

const USAGE: &str = "usage:
  enedi_content check <scenario>
  enedi_content import <scenario> <library folder>
  enedi_content export <scenario> yaml|json <folder>
  enedi_content pack scan|save-queue|commit < request.json";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args.as_slice() {
        ["check", file] => check(Path::new(file)),
        ["import", file, library] => {
            scenario_file::import(Path::new(library), &json!({"path": file})).map(|made| {
                json!({
                    "ok": true, "id": made["id"], "file": made["file"],
                    "revision": made["revision"], "missing": made["missing"],
                })
            })
        }
        ["export", file, encoding, folder] => export(Path::new(file), encoding, Path::new(folder)),
        ["pack", step] => pack(step),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    };
    let report = done.unwrap_or_else(|issue| json!({"ok": false, "issues": [issue]}));
    println!("{report}");
    if report["ok"] != json!(true) {
        std::process::exit(1);
    }
}

fn check(file: &Path) -> Result<Value, String> {
    let mut report = scenario_edit::check_file(file)?;
    if let Some(report) = report.as_object_mut() {
        report.remove("document");
    }
    Ok(report)
}

fn export(file: &Path, encoding: &str, folder: &Path) -> Result<Value, String> {
    let library = file.parent().unwrap_or(Path::new("."));
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let path = scenario_file::export(library, name, encoding, folder)?;
    Ok(json!({"ok": true, "path": path}))
}

/// The request names its own `staging_root`, `scenarios_dir` and `rulesets_dir`.
fn pack(step: &str) -> Result<Value, String> {
    let run = match step {
        "scan" => pack_launch::scan_pack,
        "save-queue" => pack_launch::save_queue,
        "commit" => pack_launch::commit_pack,
        other => return Err(format!("There is no pack step called {other}.")),
    };
    let mut request = String::new();
    std::io::stdin()
        .read_to_string(&mut request)
        .map_err(|err| err.to_string())?;
    serde_json::from_str(&run(&request)).map_err(|err| err.to_string())
}
