//! File-only author testing. Outputs go to stdout and never overwrite the source.
use enedi_core::{migration, rehearsal};
use serde::de::DeserializeOwned;
use std::{env, fs};
fn read<T: DeserializeOwned>(path: &str) -> Result<T, String> {
    let source = fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_str(&source).map_err(|e| format!("{path}: {e}"))
}
fn main() -> Result<(), String> {
    let args: Vec<_> = env::args().skip(1).collect();
    let result = match args.as_slice() {
        [cmd, path] if cmd == "import-checks" => migration::import_checks(&read(path)?)?,
        [cmd, path, case] if cmd == "run" => {
            let mut input: serde_json::Value = read(path)?;
            if input.get("scope").and_then(|v| v.as_str()) == Some("procedures_only") {
                input = input["draft"].take();
            }
            let doc = serde_json::from_value(input).map_err(|e| e.to_string())?;
            rehearsal::rehearse(&doc, read(case)?)?
        }
        [cmd, path, case] if cmd == "run-checks" => {
            let imported = migration::import_checks(&read(path)?)?;
            let doc =
                serde_json::from_value(imported["draft"].clone()).map_err(|e| e.to_string())?;
            rehearsal::rehearse(&doc, read(case)?)?
        }
        _ => return Err(
            "Usage: rehearse import-checks PROFILE | run-checks PROFILE CASE | run RULESET CASE"
                .into(),
        ),
    };
    println!("{}", serde_json::to_string_pretty(&result).unwrap());
    Ok(())
}
