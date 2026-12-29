//! Which lines of a table's transcript the story shows. The log shows every one.

use serde_json::Value;

/// Bookkeeping that is no part of the story: the pool has its own place on the
/// desk, and the last two say only that something was written down.
const ASIDE: &[&str] = &["roll_round", "waiting_roll", "condition", "fact"];

fn word<'a>(row: &'a Value, pointer: &str) -> &'a str {
    row.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn by_player(row: &Value) -> bool {
    matches!(word(row, "/role"), "player" | "user")
}

/// Whether the game or its GM says this line to the players.
pub fn is_told(row: &Value) -> bool {
    match word(row, "/role") {
        "gm" | "npc" => true,
        "system" => {
            !ASIDE.contains(&word(row, "/meta/kind")) && word(row, "/meta/status") != "waiting_roll"
        }
        _ => false,
    }
}

/// Everything told since the last typed line or the last arrival, whichever came
/// later. A press adds no line of the player's, so a fight played with buttons
/// stays in one beat. A finished game (`over`) shows all of its last place.
pub fn beat(over: bool, rows: &[Value]) -> Vec<Value> {
    let arrived = rows.iter().rposition(|row| {
        word(row, "/meta/kind") == "move" && row.pointer("/meta/ok") != Some(&Value::Bool(false))
    });
    let here = &rows[arrived.unwrap_or(0)..];
    let from = if over {
        0
    } else {
        here.iter().rposition(by_player).unwrap_or(0)
    };
    let here = &here[from..];
    let repeated = |at: usize, row: &Value| {
        word(row, "/meta/kind") == "rejection"
            && here[at + 1..].iter().any(|later| {
                word(later, "/meta/kind") == "rejection" && later["text"] == row["text"]
            })
    };
    here.iter()
        .enumerate()
        .filter(|(at, row)| by_player(row) || (is_told(row) && !repeated(*at, row)))
        .map(|(_, row)| row.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn system(kind: &str, text: &str) -> Value {
        json!({"role": "system", "text": text, "meta": {"kind": kind, "ok": true}})
    }

    fn texts(over: bool, rows: &[Value]) -> Vec<String> {
        beat(over, rows)
            .iter()
            .map(|row| word(row, "/text").to_string())
            .collect()
    }

    /// What Dicebound writes for a fight played with buttons.
    fn fight() -> Vec<Value> {
        let mut waits = system("strike", "Waiting for the roll");
        waits["meta"]["status"] = json!("waiting_roll");
        vec![
            json!({"role": "player", "text": "I look around"}),
            json!({"role": "gm", "text": "The fog holds.", "meta": {"kind": "glance"}}),
            system("roll_round", "Rolled iron → Brawn 1."),
            system("enemy_attack", "Red Townsman strikes: hit, 2 damage."),
            json!({"role": "gm", "text": "The gut turns.", "meta": {"kind": "omen", "d20": 13}}),
            waits,
            system("strike", "Bare fist: miss."),
            system("rejection", "You have an incoming attack to resolve first."),
            system("rejection", "You have an incoming attack to resolve first."),
            system("strike", "Bare fist: hit, 3 damage."),
            system("death", "Your mind gives out. You die."),
        ]
    }

    #[test]
    fn a_fight_played_with_buttons_is_told_whole() {
        let told = [
            "I look around",
            "The fog holds.",
            "Red Townsman strikes: hit, 2 damage.",
            "The gut turns.",
            "Bare fist: miss.",
            "You have an incoming attack to resolve first.",
            "Bare fist: hit, 3 damage.",
            "Your mind gives out. You die.",
        ];
        assert_eq!(texts(false, &fight()), told);
        assert_eq!(texts(true, &fight()), told);
    }

    #[test]
    fn a_new_line_or_an_arrival_starts_a_new_beat() {
        let mut rows = fight();
        rows.push(json!({"role": "gm", "text": "The Square.", "meta": {"kind": "move"}}));
        rows.push(system("strike", "Bare fist: hit."));
        assert_eq!(texts(false, &rows), ["The Square.", "Bare fist: hit."]);
        let mut shut = system("move", "The way holds.");
        shut["meta"]["ok"] = json!(false);
        rows.push(shut);
        rows.push(json!({"role": "player", "text": "I wait"}));
        rows.push(json!({"role": "system", "text": "The GM did not answer."}));
        assert_eq!(texts(false, &rows), ["I wait", "The GM did not answer."]);
        assert_eq!(texts(true, &rows).len(), 5);
    }

    #[test]
    fn a_press_named_unlike_the_typed_line_keeps_its_words() {
        let mut searched = system("kernel_action", "Search the bins — found.");
        searched["meta"]["gate"] = json!({"action": "Search the bins"});
        let rows = [json!({"role": "player", "text": "Hello"}), searched];
        assert_eq!(texts(false, &rows), ["Hello", "Search the bins — found."]);
    }
}
