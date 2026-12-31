//! Questions to the rules that need no table.

use std::path::Path;

use serde_json::{json, Map, Value};

fn text(body: &Value, key: &str) -> String {
    body[key].as_str().unwrap_or("").to_string()
}

/// The opening screen of each seat when a book is tried out.
fn tried(document: &Value, table: &Value) -> Result<Value, String> {
    use enedi_core::journeys::desk::{Desk, Person};
    let people: Vec<Person> =
        serde_json::from_value(table["people"].clone()).map_err(|err| err.to_string())?;
    let desk = Desk::new(document, people, &text(table, "seed"))?;
    let seats = desk.people().iter().filter(|person| person.kind == "pc");
    seats
        .map(|person| Ok((person.id.clone(), desk.panel(&person.id)?)))
        .collect::<Result<Map<_, _>, String>>()
        .map(Value::Object)
}

/// A question to the rules that needs no table.
pub fn call(name: &str, args: &Value) -> Result<Value, String> {
    use enedi_core as core;
    let word = |at: usize| args[at].as_str().unwrap_or("");
    let json = |at: usize| args[at].to_string();
    let list = |value: Vec<core::procedure_diagnose::Diagnostic>| {
        let rows = value
            .iter()
            .map(|row| json!({"path": row.path, "message": row.message}));
        Value::from_iter(rows).to_string()
    };
    let said = match name {
        "apply_command" => core::executor::apply_command(&json(0), &json(1))?,
        "author" => core::compile_json(&json(0)).map_err(|err| err.to_string())?,
        "authoring_schema" => core::schema().to_string(),
        "bundle" => core::document::compile_bundle(&args[0]).to_string(),
        "complete" => core::executor::complete_command(&json(0), &json(1))?,
        "creation" => match word(0) {
            "check" => core::creation_plan::check(&args[1], &args[2]).to_string(),
            "form" => core::creation_plan::form(&args[1], &args[2]).to_string(),
            _ => {
                let found = core::creation_plan::faults(&args[1]);
                let rows = found
                    .iter()
                    .map(|row| json!({"path": row.path, "message": row.message}));
                Value::from_iter(rows).to_string()
            }
        },
        "dispatch" => core::try_it::dispatch(&args[0]).to_string(),
        "evaluate" => core::executor::evaluate(&json(0), word(1), word(2))?,
        "fingerprint" => core::replay::fingerprint(&json(0))?,
        "import_checks" => core::migration::import_checks(&args[0])?.to_string(),
        "input_faults" => list(core::procedure_diagnose::input_sources(&args[0])),
        "offers" => core::offers::offers(&json(0))?,
        "plan_book" => {
            let owners = serde_json::from_value(args[1].clone()).map_err(|err| err.to_string())?;
            core::book_plan::compile(&args[0], &owners, word(2)).to_string()
        }
        "rehearse" => {
            let plan = serde_json::from_value(args[0].clone()).map_err(|err| err.to_string())?;
            let case = serde_json::from_value(args[1].clone()).map_err(|err| err.to_string())?;
            core::rehearsal::rehearse(&plan, case)?.to_string()
        }
        "replay_logged" => core::executor::replay_logged(&json(0), &json(1))?,
        "replay_traverse" => core::replay::traverse(&json(0), &json(1))?,
        "resume" => core::executor::resume(&json(0), &json(1), false)?,
        "sheet_read" => core::sheet::read(&args[0], &args[1])?.to_string(),
        "sheet_write" => core::sheet::write(&args[0], &args[1], &args[2])?.to_string(),
        "split_outputs" => core::disclosure::split(&json(0))?,
        "tick" => core::executor::tick(&json(0))?,
        "unplayable" => list(core::procedure_diagnose::unplayable(&args[0])),
        "wave3" => core::wave3::document(word(0))?.to_string(),
        "zones" => {
            let gm = args[3].as_bool().unwrap_or(false);
            core::piles::project_zones(&args[0], &args[1], word(2), gm).to_string()
        }
        "host_plan" => core::document::host_plan(&args[0]).to_string(),
        "diagnose" => list(core::procedure_diagnose::diagnose(&args[0])),
        "problems" => json!(core::journeys::diagnose(&args[0])).to_string(),
        "run" => core::executor::start(
            &args[0].to_string(),
            args[1].as_str().unwrap_or(""),
            &args[2].to_string(),
            args[3].as_str().unwrap_or("table"),
            &args[4].to_string(),
            false,
        )?,
        "lower" => core::input_sources::lower(args[0].clone())?.to_string(),
        "try" => tried(&args[0], &args[1])?.to_string(),
        "gather" => core::journeys::gather(&args[0], &args[1], &args[2])?.to_string(),
        "expand" => core::journeys::expand(&args[0])?.to_string(),
        "revision" => json!(core::rules_file::revision(args[0].as_str().unwrap_or(""))).to_string(),
        "save_rules" => {
            let root = args[0].as_str().unwrap_or("");
            core::rules_file::save(Path::new(root), &args[1])?.to_string()
        }
        other => return Err(format!("no call named {other}")),
    };
    serde_json::from_str(&said).map_err(|err| err.to_string())
}
