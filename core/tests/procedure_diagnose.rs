use enedi_core::procedure_diagnose::diagnose;
use serde_json::json;

#[test]
fn a_missing_procedure_label_is_a_diagnose_fault() {
    let document = json!({
        "version": 1,
        "revision": "1",
        "procedures": [{
            "id": "save",
            "steps": [{"op": "commit"}]
        }]
    });
    let faults = diagnose(&document);
    assert!(
        faults
            .iter()
            .any(|row| row.message.contains("a procedure needs a label")),
        "{faults:?}"
    );
}
