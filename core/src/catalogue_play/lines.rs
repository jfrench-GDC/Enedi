//! One readable line for each thing that happened.

use serde_json::Value;

use super::value::*;

/// A value as it is printed in the middle of a line. An unset one says so.
pub(crate) fn printed(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

pub(crate) fn joined(list: &Value, between: &str) -> String {
    let shown: Vec<String> = rows(list).iter().map(printed).collect();
    shown.join(between)
}

/// The first of several fields that says something.
pub(crate) fn first(result: &Value, keys: &[&str], other: &str) -> String {
    keys.iter()
        .map(|key| &result[*key])
        .find(|value| truthy(value))
        .map_or_else(|| other.to_string(), printed)
}

fn face(face: &Value) -> String {
    let bits: Vec<String> = face
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, number)| format!("{name} {}", printed(number)))
        .collect();
    either(bits.join(" + "), "blank")
}

fn pool(pool: &Value) -> String {
    let bits: Vec<String> = pool
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, number)| truthy(number))
        .map(|(name, number)| format!("{name} ×{}", printed(number)))
        .collect();
    either(bits.join(", "), "empty")
}

pub(crate) fn effect(effect: &Value) -> String {
    let bits: Vec<String> = effect
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, value)| match key.as_str() {
            "damage" => format!("{} damage", printed(value)),
            "heal" => format!("heals {}", printed(value)),
            "sanity" => format!("sanity {:+}", whole(value)),
            "grant" if value.is_array() => format!("gained {}", joined(value, ", ")),
            "grant" => format!("gained {}", printed(value)),
            "journal" => "journal updated".into(),
            "condition" => format!("condition: {}", printed(value)),
            _ => format!("{key}: {}", printed(value)),
        })
        .collect();
    bits.join("; ")
}

fn with_says(line: String, result: &Value) -> String {
    let mut bits = vec![line];
    bits.extend(rows(&result["says"]).iter().map(printed));
    bits.join(" ")
}

/// ` Sanity 40 → 37.` when it moved.
fn sanity(result: &Value) -> String {
    let (from, to) = (&result["sanity_from"], &result["sanity_to"]);
    if to.is_null() || from == to {
        return String::new();
    }
    format!("Sanity {} → {}.", printed(from), printed(to))
}

fn check(result: &Value) -> String {
    let res = &result["result"];
    let word = |key: &str| printed(&res[key]);
    let ability = res.get("ability").map_or("check".into(), printed);
    if truthy(&res["level"]) && res["roll"].is_null() {
        // Only a percentile check has one roll and a rating. The rest say what fell.
        let faces = if truthy(&res["dice"]) {
            joined(&res["dice"], ", ")
        } else {
            word("natural")
        };
        let level = word("level").replace('-', " ").to_lowercase();
        return format!(
            "{ability}: rolled {faces} for {}. {}.",
            word("total"),
            capitalised(&level)
        );
    }
    if truthy(&res["level"]) {
        return format!(
            "{ability}: {} is a {} (rating {}, {} needed).",
            word("roll"),
            word("level"),
            word("value"),
            word("difficulty")
        );
    }
    let done = if truthy(&res["success"]) {
        "success"
    } else {
        "fail"
    };
    format!(
        "{ability}: {} vs DC {} → {done}.",
        word("total"),
        word("dc")
    )
}

/// A card or an object used on something.
fn use_line(result: &Value, card: bool) -> String {
    let label = if truthy(&result["item_name"]) {
        &result["item_name"]
    } else {
        &result["item"]
    };
    let mut line = format!(
        "{}.{}: {}",
        printed(label),
        printed(&result["ability"]),
        printed(&result["result"])
    );
    let dealt = whole(&result["damage"]);
    if dealt != 0 {
        let who = first(result, &["target_name", "target"], "them");
        line += &format!(" — {dealt} damage to {who}");
        if !result["new_hp"].is_null() {
            line += &format!(" (now {} hp)", printed(&result["new_hp"]));
        }
        if card && truthy(&result["damage_dice"]) {
            line += &format!(" [{}]", joined(&result["damage_dice"], ", "));
        }
    } else if truthy(&result["effect"]) {
        line += &format!(" — {}", effect(&result["effect"]));
    } else if card && matches!(result["result"].as_str(), Some("fail" | "failure")) {
        line += " — no damage";
    }
    if !card && truthy(&result["broken"]) {
        line += " It breaks.";
    }
    line + "."
}

fn blow(what: &str, rolled: &Value, against: &Value, hit: &Value, damage: &Value) -> String {
    let landed = if truthy(hit) { "hit" } else { "miss" };
    let hurt = if truthy(damage) {
        format!(", {} damage", printed(damage))
    } else {
        String::new()
    };
    format!(
        "{what} {} vs AC {} → {landed}{hurt}.",
        printed(rolled),
        printed(against)
    )
}

fn foe_blow(result: &Value) -> String {
    let hit = truthy(&result["hit"]);
    let armour = result.get("effective_ac").unwrap_or(&result["ac"]);
    let dealt = whole(&result["damage"]);
    let who = first(result, &["attacker_name"], "An enemy");
    let named = text(&result["attack_name"]);
    let mut verb = if named.is_empty() {
        format!("{who} strikes")
    } else {
        format!("{who} · {named}")
    };
    let pick = &result["attack_choice"];
    if truthy(pick) && pick.is_object() && !named.is_empty() {
        verb += &format!(" ({} {})", printed(&pick["die"]), printed(&pick["face"]));
    }
    let shown = if truthy(&result["dice"]) {
        let faces: Vec<String> = rows(&result["dice"])
            .iter()
            .filter(|face| !face.is_null())
            .map(printed)
            .collect();
        faces.join(" · ")
    } else if result["d20"].is_null() {
        String::new()
    } else {
        printed(&result["d20"])
    };
    let landed = if hit { "hit" } else { "miss" };
    let hurt = if hit && dealt != 0 {
        format!(", {dealt} damage")
    } else {
        String::new()
    };
    let line = text(&result["attack_line"]);
    let told = format!(
        "{verb}: d20 {shown} vs AC {} → {landed}{hurt}.",
        printed(armour)
    );
    if hit && !line.is_empty() {
        format!("{told} {line}")
    } else {
        told
    }
}

fn reaction(result: &Value) -> String {
    let pending = &result["pending_attack"];
    let counter = [&result["counter"], &pending["last_counter"]]
        .into_iter()
        .find(|row| truthy(row))
        .unwrap_or(&Value::Null);
    let face = &counter["d20"];
    if truthy(&counter["success"]) {
        let rolled = if face.is_null() {
            String::new()
        } else {
            format!(" d20 {}", printed(face))
        };
        let landed = if truthy(&pending["would_hit"]) {
            "it still hits"
        } else {
            "you slip it"
        };
        return format!(
            "You {}{rolled}: {landed}. Effective AC {}.",
            printed(&result["reaction"]),
            printed(&pending["effective_ac"])
        );
    }
    let lands = either(
        first(counter, &["text", "note"], "").trim().to_string(),
        "The counter fails — the blow lands.",
    );
    if face.is_null() {
        lands
    } else {
        format!("{lands} (d20 {})", printed(face))
    }
}

/// The line the table reads for one result.
pub(crate) fn line(result: &Value) -> String {
    if result["status"] == "waiting_roll" {
        return "Waiting for the roll".into();
    }
    let word = |key: &str| printed(&result[key]);
    let or = |keys: &[&str], other: &str| first(result, keys, other);
    match result["kind"].as_str().unwrap_or_default() {
        "roll_round" => {
            let bits: Vec<String> = rows(&result["shown"])
                .iter()
                .map(|die| format!("{} → {}", printed(&die["die"]), face(&die["face"])))
                .collect();
            let line = format!(
                "Rolled {}. Pool: {}.",
                bits.join(", "),
                pool(&result["pool"])
            );
            [line, sanity(result)].join(" ").trim_end().to_string()
        }
        "clock" => or(&["line", "note", "clock"], ""),
        "use_ability" => use_line(result, true),
        "improvise" => use_line(result, false),
        "equip" if truthy(&result["from_take"]) => format!("Took {} into hand.", word("item")),
        "equip" => {
            let stowed = if truthy(&result["replaced"]) {
                format!(" (stowed {})", word("replaced"))
            } else {
                String::new()
            };
            format!(
                "Readied {}{stowed}. It becomes active next round.",
                word("item")
            )
        }
        "unequip" => format!("Stowed {}.", word("item")),
        "extinguish" | "relight" => or(&["note"], ""),
        "strike" => blow(
            "Bare fist: d20",
            &result["d20"],
            &result["ac"],
            &result["hit"],
            &result["damage"],
        ),
        "check" => check(result),
        "attack" => {
            let res = &result["result"];
            blow(
                "attack:",
                &res["total"],
                &res["ac"],
                &res["hit"],
                &res["damage"],
            )
        }
        "react" => reaction(result),
        "omen" => or(&["line", "effect"], "An omen takes hold."),
        "death" => or(&["line"], "You die."),
        "victory" => or(&["line"], "The case is closed."),
        "rout" => or(&["line"], "The town comes apart. Run."),
        "cure" => {
            let spent: Vec<String> = fields(&result["cost"])
                .iter()
                .map(|(name, number)| format!("{} {name}", printed(number)))
                .collect();
            format!(
                "{} clears. Spent {}.",
                or(&["name"], "The omen"),
                spent.join(", ")
            )
        }
        "enemy_attack" => foe_blow(result),
        "damage" | "heal" => format!("{}: now {} hp.", word("kind"), word("new_hp")),
        "transfer" => {
            if result.get("ok").is_none_or(truthy) {
                format!("{}: {} → {}.", word("item"), word("from"), word("to"))
            } else {
                format!("{}: transfer rejected.", word("item"))
            }
        }
        "take" => format!("You take the {}.", or(&["name", "item"], "None")),
        "depart" => "He casts off with you. The slipway falls behind.".into(),
        "remain" => "The captain leaves you on the dock.".into(),
        "glance" => or(&["note"], "You look around."),
        "look" => or(&["note"], "You look into the fog."),
        "study" => or(&["note"], "You study the mark."),
        "recall" => or(&["note"], "You remember the mark."),
        "examine" => or(&["note"], "You look closer."),
        "read" => or(&["note"], "You read it."),
        "talk" => {
            // The spoken reply is the narrator's, so only the numbers are told here.
            if truthy(&result["perform"]) || text(&result["text"]).is_empty() {
                return sanity(result);
            }
            let sanity = sanity(result);
            if sanity.is_empty() {
                word("text")
            } else {
                format!("{} {sanity}", word("text"))
            }
        }
        "roll" => format!("{} = {}.", word("formula"), word("total")),
        "move" => {
            if truthy(&result["stayed"]) {
                return String::new();
            }
            let bits = [
                or(&["name", "location"], ""),
                text(&result["description"]),
                text(&result["woke"]),
            ];
            let said: Vec<String> = bits.into_iter().filter(|bit| !bit.is_empty()).collect();
            said.join(" ")
        }
        "force_exit" => {
            let note = text(&result["note"]);
            let name = or(&["name", "location"], "the door").trim().to_string();
            if truthy(&result["already_open"]) {
                format!("{name} is already open.")
            } else if !note.is_empty() {
                note
            } else if truthy(&result["opened"]) {
                format!("You force your way into {name}.")
            } else {
                format!("The way into {name} holds.")
            }
        }
        "objective" => {
            let (status, name) = (or(&["status"], "open"), or(&["name"], "aim"));
            if status == "complete" {
                format!("{name} — complete.")
            } else {
                format!("Objective {name}: {status}.")
            }
        }
        "objective_update" => format!("Objective: {}", or(&["description", "name"], "aim")),
        "condition" => "Condition changed.".into(),
        "fact" => "A fact was recorded.".into(),
        "face_points" => {
            let many = if result["amount"] == 1 { "" } else { "s" };
            format!(
                "You earn {} face-point{many} ({}).",
                or(&["amount"], "0"),
                or(&["reason"], "progress")
            )
        }
        "spend_face" => format!(
            "You spend a face-point on the {} die ({}).",
            or(&["die"], "die"),
            word("attribute")
        ),
        "third_die" if truthy(&result["already"]) => "A third die is already yours.".into(),
        "third_die" => "A third die unlocks — blank faces waiting for face-points.".into(),
        "quilp_bargain" => or(&["text"], "Quilp keeps his bargain."),
        "quorum_move" => super::debate::line(result),
        "advance_turn" => with_says("Turn ended.".into(), result),
        "kernel_action" => {
            let label = or(&["label"], "Action");
            let rolled = if result["roll"].is_null() {
                String::new()
            } else {
                format!(" — {}", word("roll"))
            };
            let outcome = &result["outcome"];
            if truthy(outcome) {
                let told = printed(&outcome["label"]);
                let struggle = &result["struggle"];
                if truthy(struggle) {
                    return format!(
                        "{label} — {told} ({} to {} {}).",
                        printed(&struggle["strength"]),
                        printed(&struggle["opposition"]),
                        printed(&struggle["icon"])
                    );
                }
                let line = if rolled.is_empty() {
                    format!("{label} — {told}.")
                } else {
                    format!("{label}{rolled}, {told}.")
                };
                return with_says(line, result);
            }
            if rolled.is_empty() {
                format!("{label}.")
            } else if truthy(&result["hit"]) {
                format!("{label}{rolled}, hit.")
            } else {
                format!("{label}{rolled}, miss.")
            }
        }
        kind => {
            // The GM's tools: name the ruling and the numbers it came to.
            let told = match &result["result"] {
                Value::Object(_) => &result["result"],
                _ => result,
            };
            let bits: Vec<String> = fields(told)
                .iter()
                .filter(|(key, value)| {
                    !matches!(key.as_str(), "kind" | "ok" | "actor")
                        && (value.is_string() || value.is_number() || value.is_boolean())
                })
                .map(|(key, value)| format!("{} {}", key.replace('_', " "), printed(value)))
                .collect();
            let name = capitalised(&kind.replace('_', " "));
            if bits.is_empty() {
                format!("{name}.")
            } else {
                format!("{name}: {}.", bits.join(", "))
            }
        }
    }
}
