//! What the engine has just settled, told to the GM's model so that it can
//! narrate that and nothing else.

use serde_json::Value;

use super::{shown, shown_or};
use crate::catalogue_play::value::*;

const NOTHING_HAPPENED: &str = "No engine beat this turn — only conversation and presence. \
    Narrate briefly in character. NPCs may speak ONLY from their knows lists \
    in GAME STATE (hard ceiling). If asked beyond that, they hedge or refuse; \
    they do not invent lore or secrets. Do not emit actions. ";
const SETTLED: &str = "The engine has resolved the attempt. Narrate only the consequence, \
    in character. Do not repeat the player's words. \
    NPC speech stays inside each person's knows list — invent nothing beyond it. ";
const LIMITS: &str = "If this was a look, the result is success, partial, or failure. \
    Narrate only that note. Success names the places, not every tool. \
    Partial names only the place in the note. Failure names nothing. \
    If the look was refused because the pool holds no Vision, narrate the \
    round's dice and the pool, and keep hidden what stays hidden. \
    If this was an examine, narrate only what that one place held. \
    Do not invent objects, and do not emit another look. \
    Emit depart only when the player asked to leave with the captain and a \
    plea to leave succeeded. Emit remain only when the player told him to go \
    without them. A knife check is not that plea. Do not invent a success \
    the engine did not record, and do not say an item changed hands unless \
    a result says so.";

fn beat(told: &str) -> String {
    format!(
        "Place clock. AUTHORITATIVE BEAT: <<<\n{told}\n>>> \
         Narrate that beat in the scenario voice, second person as you. \
         Do not paste it verbatim as a brochure. Do not invent a different threat. \
         No dice talk."
    )
}

fn first(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .map(|key| raw_text(&row[*key]))
        .find(|told| !told.is_empty())
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// One result, or nothing when there is nothing to tell of it.
fn told(row: &Value) -> Vec<String> {
    let one = |line: String| vec![line];
    let note = text(&row["note"]);
    match row["kind"].as_str().unwrap_or_default() {
        "check" => {
            let result = &row["result"];
            let ability = if result.get("ability").is_some() {
                shown(&result["ability"])
            } else {
                String::new()
            };
            let landed = if truthy(&result["success"]) {
                "success"
            } else {
                "failure"
            };
            one(format!(
                "Check {ability}: total {} vs DC {} -> {landed}.",
                shown(&result["total"]),
                shown(&result["dc"])
            ))
        }
        "look" => one(format!(
            "Look result {}. WHAT WAS FOUND (authoritative — invent nothing): \
             <<<\n{note}\n>>> Second person as you. Do not emit actions.",
            shown(&row["result"])
        )),
        "examine" => one(format!(
            "Examine {}. WHAT WAS FOUND (authoritative — invent nothing absent): \
             <<<\n{note}\n>>> Second person as you. Do not paste the note verbatim as a brochure. \
             Do not emit actions.",
            either(first(row, &["feature", "name"]), "a place")
        )),
        "read" => one(format!(
            "Read {}. THE PAGE is shown separately on screen — do NOT paste or closely rewrite \
             its body into your narration. Authoritative page (for atmosphere only; \
             invent nothing absent): <<<\n{}\n>>> \
             Narrate only a sentence or two of framing for reading — not the page itself. \
             Second person as you. Do not invent NPC speech. Do not add a secret the page \
             does not contain. Do not roll. Do not emit actions.",
            shown_or(&row["name"], &row["item"]),
            first(row, &["text", "note"])
        )),
        "glance" => one(format!(
            "Glance. WHAT STANDS IN SIGHT (authoritative — invent nothing): <<<\n{note}\n>>> \
             Do not say the place is empty of what this names. Second person as you. \
             Do not emit actions."
        )),
        "talk" => one(talk(row)),
        "omen" => one(format!(
            "Omen. AUTHORITATIVE BEAT: <<<\n{}\n>>> \
             Narrate it in the scenario voice, second person as you. No dice talk. No actions.",
            first(row, &["line", "effect"])
        )),
        "clock" => one(format!(
            "{} No actions.",
            beat(&first(row, &["line", "note", "clock"]))
        )),
        "roll_round" => {
            let mut pool: Vec<(String, Value)> = fields(&row["pool"]).into_iter().collect();
            pool.sort_by(|a, b| a.0.cmp(&b.0));
            let pool: Vec<String> = pool
                .iter()
                .map(|(name, points)| format!("{name} {}", shown(points)))
                .collect();
            let pool = either(pool.join(", "), "no points");
            let mut out = one(format!(
                "Round rolled for the player: the pool is now {pool}."
            ));
            let clock = text(&row["clock"]);
            if !clock.is_empty() {
                out.push(format!(
                    "{} Do not emit another action for it.",
                    beat(&clock)
                ));
            }
            out
        }
        "move" => arrival(row),
        "take" => one(format!(
            "Take: the player now holds {}.",
            shown_or(&row["name"], &row["item"])
        )),
        "transfer" => one(format!(
            "Transfer: {} moved from {} to {}.",
            shown(&row["item"]),
            shown(&row["from"]),
            shown(&row["to"])
        )),
        kind @ ("damage" | "heal") => one(format!(
            "{}: the target is now at {} HP.",
            capitalised(kind),
            shown(&row["new_hp"])
        )),
        _ => Vec::new(),
    }
}

fn talk(row: &Value) -> String {
    let topic = shown(&row["topic"]);
    let said = raw_text(&row["text"]);
    if !truthy(&row["perform"]) && !said.trim().is_empty() {
        return format!(
            "Talk {topic}. AUTHORITATIVE LINE (add no lore): <<<\n{said}\n>>> \
             This already happened. Do not contradict it, do not invent explanations \
             around it, and do not emit depart or remain for it."
        );
    }
    let who = either(raw_text(&row["who"]), "the NPC");
    let learned: Vec<String> = rows(&row["learned"]).iter().map(shown).collect();
    let learned = if learned.is_empty() {
        String::new()
    } else {
        format!(" The player newly learned: {}.", learned.join(", "))
    };
    format!(
        "Talk with {who} (topic {topic}).{learned} \
         Perform {who}'s reply as a person answering what was said. \
         Speak ONLY from their HARD CEILING in GAME STATE — invent nothing \
         beyond it; do not dump every fact they know; if asked beyond the \
         ceiling, hedge or refuse. Their reply is ONE line that answers \
         this question, not a recital of their voice sample. If they speak, \
         your narration must not say they stay silent or offer nothing. \
         Do not emit depart or remain unless the \
         player asked to leave with them or sent them away."
    )
}

fn arrival(row: &Value) -> Vec<String> {
    if truthy(&row["stayed"]) {
        return Vec::new();
    }
    let name = shown_or(&row["name"], &row["location"]);
    let place = text(&row["description"]);
    let mut out = vec![if place.is_empty() {
        format!(
            "Return to {name}. A brief second-person beat only — do not re-describe the place as if \
             new, and do not repeat the location blurb. Do not emit actions."
        )
    } else {
        format!(
            "Arrive at {name}. PLACE (authoritative facts from the graph — render in second-person \
             prose matching VOICE; do not paste as a travel brochure; invent no exits \
             or secrets): <<<\n{place}\n>>> \
             Second person as you. Never open with 'You come to'. Do not emit actions."
        )
    }];
    let woke = text(&row["woke"]);
    if !woke.is_empty() {
        out.push(format!(
            "Also true now (must appear in the narration): <<<\n{woke}\n>>>"
        ));
    }
    out
}

/// Tell the model what came of an attempt, in the scenario's `voice`.
pub(super) fn consequence(results: &[Value], refused: &[Value], voice: &str) -> String {
    let voice = format!("VOICE (authoritative): {voice}");
    if results.is_empty() && refused.is_empty() {
        return format!("{NOTHING_HAPPENED}{voice}");
    }
    let mut out = vec![format!("{SETTLED}{voice}")];
    out.extend(results.iter().flat_map(told));
    out.extend(
        refused
            .iter()
            .map(|row| format!("Rejected: {}", shown(&row["reason"]))),
    );
    out.push(LIMITS.into());
    out.join(" ")
}
