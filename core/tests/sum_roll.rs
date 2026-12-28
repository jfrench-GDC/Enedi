//! A summed total with no difficulty has to be used, and Python's publisher agrees.
use enedi_core::procedure_diagnose::diagnose;
use serde_json::{json, Value};

fn refused(steps: Value, outputs: Value) -> bool {
    let document = json!({
        "version": 1, "revision": "sum",
        "resources": [{"id": "light", "min": 0, "max": 9, "initial": 1, "owner": "personal"}],
        "procedures": [{"id": "try", "label": "Try", "steps": steps, "outputs": outputs}]
    });
    diagnose(&document)
        .iter()
        .any(|row| row.message.contains("a sum roll without a difficulty"))
}

#[test]
fn a_total_that_reaches_nothing_is_refused_and_a_used_one_is_not() {
    let roll = json!({"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6});
    let total = json!({"read": "die", "reading": "sum"});
    let store = json!({"op": "set", "name": "total", "value": total});
    let light = |amount: Value| json!({"op": "adjust", "resource": "light", "amount": amount});
    let none = json!([]);
    assert!(refused(
        json!([roll, light(json!({"lit": 1}))]),
        none.clone()
    ));
    assert!(refused(json!([roll, store]), none.clone()));
    for steps in [
        json!([roll]),
        json!([roll, light(total.clone())]),
        json!([roll, store, light(json!({"ref": "total"}))]),
        json!([roll, {"op": "compare", "as": "margin", "left": total, "right": {"lit": 4}}]),
        json!([roll, {"op": "read", "roll": "die", "as": "seen"}]),
    ] {
        assert!(!refused(steps.clone(), none.clone()), "{steps}");
    }
    assert!(!refused(
        json!([roll, store]),
        json!([{"name": "total", "type": "number"}])
    ));
}
