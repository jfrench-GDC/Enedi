use enedi_core::rehearsal::rehearse;
use serde_json::{json, Value};

fn harbour(position: usize) -> Value {
    let rules = serde_json::from_str(include_str!("harbour.json")).unwrap();
    let mut case: Value = serde_json::from_str(include_str!("harbour-case.json")).unwrap();
    case["commands"][0]["positions"][0] = json!(position);
    rehearse(&rules, serde_json::from_value(case).unwrap()).unwrap()["receipts"][0].clone()
}

#[test]
fn positions_read_authored_faces_and_blank_is_distinct_from_zero() {
    for (i, face) in [
        json!({"symbol":"Glow"}),
        json!("blank"),
        json!({"number":0}),
    ]
    .iter()
    .enumerate()
    {
        let receipt = harbour(i + 1);
        assert_eq!(receipt["accepted"], true);
        let roll = receipt["trace"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["die"] == "ada.die.signal")
            .unwrap();
        assert_eq!(&roll["face"], face);
    }
}

#[test]
fn invalid_forced_draws_leave_the_character_at_the_pier() {
    for pos in [0, 4] {
        let r = harbour(pos);
        assert_eq!(r["reason"], "Invalid face position");
        assert_eq!(r["state"]["locations"]["ada"], "port.place.pier");
        assert_eq!(r["state"]["balances"]["ada.resource.oil"], 2);
        assert_eq!(r["outputs"], json!({}));
    }
}
