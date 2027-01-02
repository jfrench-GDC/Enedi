use enedi_core::executor::{replay_start, resume_value, tape_digests};
use serde_json::{json, Value};

/// Requirement 01 asks that the 461 reference tapes match. Its other clause is a run of
/// `cargo enedi gate` on the product owner's Mac, which docs/plan.md records under M8.
#[test]
fn plain_procedure_tapes_match_the_python_runner() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../engine/tests/golden/procedure_tapes.json");
    let data: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let documents = data["documents"].as_object().unwrap();
    let mut matched = 0;
    let mut failed = Vec::new();
    for (index, tape) in data["tapes"].as_array().unwrap().iter().enumerate() {
        let doc = &documents[tape["document"].as_str().unwrap()];
        let procedure = tape.get("procedure").and_then(Value::as_str).unwrap_or("");
        let mut session = tape["session"].clone();
        session["document"] = doc.clone();
        let break_after = tape["break_after_pay"].as_bool().unwrap_or(false);
        let result = if tape["kind"] == "start" {
            let listeners = tape
                .get("listeners")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            replay_start(
                session,
                procedure,
                tape.get("inputs").unwrap_or(&json!({})),
                tape.get("actor").and_then(Value::as_str).unwrap_or("table"),
                &listeners,
                break_after,
            )
        } else {
            resume_value(
                session,
                tape.get("choice").unwrap_or(&Value::Null),
                break_after,
            )
        };
        match result {
            Ok(value) => {
                let got = tape_digests(&value);
                if got == tape["expect"] {
                    matched += 1;
                } else if failed.len() < 6 {
                    failed.push(format!(
                        "tape {index} {} {procedure}\n expect {}\n got    {got}",
                        tape["kind"], tape["expect"]
                    ));
                } else {
                    failed.push(format!("tape {index}"));
                }
            }
            Err(err) => {
                if failed.len() < 6 {
                    failed.push(format!("tape {index} {} {procedure}: {err}", tape["kind"]));
                } else {
                    failed.push(format!("tape {index}"));
                }
            }
        }
    }
    assert!(
        failed.is_empty(),
        "{matched} tapes matched\n{}",
        failed.join("\n")
    );
    assert_eq!(
        matched, 461,
        "every golden procedure tape matches the Python runner"
    );
}
