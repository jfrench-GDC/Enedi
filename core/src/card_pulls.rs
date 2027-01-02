//! Drawing cards one after another until something stops it.
//!
//! A `pull` step draws a number of cards, and goes on for every card that shows one
//! mark (`more`) until one shows another (`stop`). Cards are laid aside until the last
//! one is drawn, so none comes up twice and every chain ends. `empty` says what happens
//! when the supply runs out. Later steps read the cards like any others an earlier step
//! found, and whether a card was one of those asked for or came as a bonus.

use serde_json::{json, Value};

use crate::card_layouts::mark;
use crate::piles::{card_id, zone_meta};

pub const KEYS: [&str; 7] = [
    "from",
    "to",
    "count",
    "more",
    "stop",
    "empty",
    "reshuffle_from",
];
/// What to do when no card is left.
pub const EMPTY: [&str; 3] = ["stop", "refuse", "reshuffle"];

/// A card that was drawn, and whether another one brought it.
pub struct Drawn {
    pub card: Value,
    pub bonus: bool,
}

/// Draw the cards. `next` gives one card at a time, and none once the supply is gone.
pub fn pull(
    doc: &Value,
    step: &Value,
    count: i64,
    mut next: impl FnMut() -> Result<Option<Value>, String>,
) -> Result<Vec<Drawn>, String> {
    let shows = |card: &Value, key: &str| {
        let name = step[key].as_str().unwrap_or("");
        !name.is_empty() && mark(doc, &card_id(card), name) > 0
    };
    let mut out = vec![];
    for _ in 0..count.max(0) {
        let mut bonus = false;
        loop {
            let Some(card) = next()? else {
                return Ok(out);
            };
            let (more, stop) = (shows(&card, "more"), shows(&card, "stop"));
            out.push(Drawn { card, bonus });
            if stop {
                return Ok(out);
            }
            if !more {
                break;
            }
            bonus = true;
        }
    }
    Ok(out)
}

/// The cards as later steps read them. `held` is the pile they went to, with them in it.
pub fn found(doc: &Value, held: &[Value], drawn: &[Drawn]) -> Vec<Value> {
    let start = held.len() - drawn.len();
    let rows = drawn.iter().enumerate().map(|(n, row)| {
        let id = card_id(&row.card);
        let before = held[..start + n].iter().filter(|card| card_id(card) == id);
        let handle = match before.count() {
            0 => id.clone(),
            copies => format!("{id}#{}", copies + 1),
        };
        json!({"id": handle, "value": id, "label": crate::journeys::label(doc, "cards", &id),
            "kind": "card", "place": n + 1, "bonus": i64::from(row.bonus)})
    });
    rows.collect()
}

/// What is wrong with one `pull` step, by the field it is about.
pub fn step_faults(document: &Value, step: &Value) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![];
    let pile = |key: &str| zone_meta(document, step[key].as_str().unwrap_or(""));
    if pile("from").is_none() {
        out.push(("from", "choose the pile to draw from"));
    }
    // Everyone counts what was drawn, so the cards have to lie open.
    let open = pile("to").is_some_and(|zone| {
        !matches!(zone["visibility"].as_str(), Some("gm" | "owner"))
            && !crate::card_ties::in_play(document, step["to"].as_str().unwrap_or(""))
    });
    if !open || step["to"] == step["from"] {
        out.push(("to", "choose another pile that everyone can see"));
    }
    if !step["empty"]
        .as_str()
        .is_some_and(|way| EMPTY.contains(&way))
    {
        out.push(("empty", "say what happens when no card is left"));
    }
    let again = &step["reshuffle_from"];
    if step["empty"] == "reshuffle" && (pile("reshuffle_from").is_none() || *again == step["from"])
    {
        out.push(("reshuffle_from", "choose another pile this book has"));
    }
    for key in ["more", "stop"] {
        let name = step[key].as_str().unwrap_or("");
        let shown = crate::card_layouts::rows(document, "cards")
            .any(|card| mark(document, &card_id(card), name) > 0);
        if !step[key].is_null() && !shown {
            out.push((key, "choose a mark that a card shows"));
        }
    }
    if !step["more"].is_null() && step["more"] == step["stop"] {
        out.push(("stop", "one mark cannot both go on and stop"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deck(step: Value, count: i64, cards: &[&str]) -> Vec<(String, bool)> {
        let doc = json!({"cards": [{"id": "roll", "icons": {"on": 1}}, {"id": "end", "icons": {"halt": 1}},
            {"id": "both", "icons": {"on": 1, "halt": 1}}, {"id": "plain"}]});
        let mut left = cards.iter().map(|id| json!(id));
        let drawn = pull(&doc, &step, count, || Ok(left.next())).unwrap();
        drawn
            .iter()
            .map(|row| (card_id(&row.card), row.bonus))
            .collect()
    }

    #[test]
    fn a_mark_goes_on_and_another_stops() {
        let step = json!({"more": "on", "stop": "halt"});
        let row = |id: &str, bonus: bool| (id.to_string(), bonus);
        assert_eq!(
            deck(step.clone(), 1, &["roll", "roll", "plain", "plain"]),
            [row("roll", false), row("roll", true), row("plain", true)]
        );
        assert_eq!(
            deck(step.clone(), 3, &["plain", "both", "plain"]),
            [row("plain", false), row("both", false)]
        );
        // Without the mark that goes on, a card that shows it is one like any other.
        assert_eq!(deck(json!({}), 1, &["roll", "plain"]), [row("roll", false)]);
        assert_eq!(deck(step, 2, &["roll"]), [row("roll", false)]);
    }

    #[test]
    fn copies_of_a_card_are_told_apart_in_the_pile_they_went_to() {
        let drawn = [json!("a"), json!("a")].map(|card| Drawn { card, bonus: false });
        let held = ["a", "b", "a", "a"].map(|id| json!(id));
        let rows = found(&json!({}), &held, &drawn);
        assert_eq!(
            (&rows[0]["id"], &rows[1]["id"]),
            (&json!("a#2"), &json!("a#3"))
        );
    }

    #[test]
    fn a_draw_that_says_nothing_of_an_empty_pile_is_refused() {
        let doc = json!({"zones": [{"id": "deck", "visibility": "gm"},
            {"id": "row", "visibility": "public"}]});
        let said = |step: Value| -> Vec<&str> {
            let found = step_faults(&doc, &step).into_iter();
            found.map(|row| row.0).collect()
        };
        assert_eq!(said(json!({"from": "deck", "to": "row"})), ["empty"]);
        assert_eq!(
            said(json!({"from": "row", "to": "deck", "empty": "reshuffle", "more": "x"})),
            ["to", "reshuffle_from", "more"]
        );
    }
}
