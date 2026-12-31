//! Rust and Python refuse the same summed totals when a book is published.

use serde_json::{json, Value};

use crate::table::*;
use crate::written::*;

fn roll() -> Value {
    json!({"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6})
}

fn total() -> Value {
    json!({"read": "die", "reading": "sum"})
}

fn store() -> Value {
    json!({"op": "set", "name": "total", "type": "number", "value": total()})
}

fn light(amount: &Value) -> Value {
    json!({"op": "adjust", "resource": "light", "amount": amount})
}

#[test]
fn both_publishers_agree() {
    for (refused, steps) in [
        (true, json!([roll(), light(&json!({"lit": 1}))])),
        (true, json!([roll(), store()])),
        (false, json!([roll()])),
        (false, json!([roll(), light(&total())])),
        (
            false,
            json!([roll(), store(), light(&json!({"ref": "total"}))]),
        ),
    ] {
        let doc = document(
            json!([construct("try", "Try", steps.clone(), json!({}))]),
            json!({
                "revision": "sum",
                "resources": [
                    {"id": "light", "min": 0, "max": 9, "initial": 1, "owner": "personal"}
                ]
            }),
        );
        let found = list(
            publication_errors(&doc)
                .rows()
                .iter()
                .map(|row| &row["message"]),
        );
        let bundle = call(
            "bundle",
            json!([
                {
                    "id": "sum",
                    "name": "Sum",
                    "family": "blank",
                    "sheet": "written",
                    "procedures": doc
                }
            ]),
        );
        let native = list(
            bundle["diagnostics"]
                .or(json!([]))
                .rows()
                .iter()
                .map(|row| text(&row["message"])),
        );
        {
            let _case = in_case(json!({"steps": steps}));
            assert_eq!(
                found.rows().iter().any(|row| row.has("sum roll")),
                refused,
                "{}",
                found
            );
            assert_eq!(
                native.rows().iter().any(|row| row.has("sum roll")),
                refused,
                "{}",
                native
            );
        }
    }
}
