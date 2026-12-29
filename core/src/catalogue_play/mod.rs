//! Play for the shipped catalogue games, over the same saved campaign the
//! Python table keeps. A rule this host does not have yet comes back marked
//! `missing`, with nothing changed, so the caller can leave the game where it is.

mod argue;
mod captain;
mod check;
mod clocks;
mod creation;
mod debate;
mod desk;
mod dice;
mod fight;
mod forge;
mod gate;
mod gear;
mod gm;
mod journal;
mod light;
mod lines;
pub mod live;
mod log;
mod omens;
mod pool;
mod pool_blows;
mod pool_cards;
mod pool_moves;
mod procedures;
mod rolls;
mod scene;
mod speech;
mod start;
mod story;
mod table;
mod talk;
mod theater;
mod value;
mod view;

use serde_json::{json, Value};

use crate::provider;
use table::{missing, refuse, Play, Table};
use value::{either, ids, quoted, raw_text, truthy, whole};

/// Actions of the shared scene that this host does not have yet.
const LATER: &[&str] = &[
    "spend_face",
    "quilp_bargain",
    "roll_round",
    "use_ability",
    "strike",
    "improvise",
    "study",
    "recall",
];

pub use table::Refusal;

/// Apply one action to a saved campaign.
///
/// The request names the `profile`, the `campaign` and the action's `spec`: its
/// `type`, the `actor`, and the fields that action reads. A refused action
/// returns the campaign as it came in. A `request` in place of a `spec` is what
/// a player's screen sent, and the answer is the whole reply to it. A `draft` is a
/// character being made, to be checked by its ruleset's rules.
pub fn act(request: Value) -> Value {
    if request["request"].is_object() {
        return desk::answer(request);
    }
    if request["check"].is_object() {
        return json!(check::issues(&request["check"], &request["profile"]));
    }
    if request["draft"].is_object() {
        return creation::answer(&request["draft"], &request["profile"]);
    }
    if request["scenario"].is_object() {
        return begin(&request);
    }
    let Value::Object(mut request) = request else {
        return json!({"ok": false, "reason": "a request must be an object"});
    };
    let mut take = |key: &str| request.remove(key).unwrap_or(Value::Null);
    let (profile, campaign, spec) = (take("profile"), take("campaign"), take("spec"));
    let mut table = Table::new(campaign.clone(), profile);
    table.cast = take("cast");
    match perform(&mut table, &spec) {
        Ok(mut result) => {
            table.keep_dice();
            if let Some(result) = result.as_object_mut() {
                result.insert("ok".into(), json!(true));
            }
            json!({
                "ok": true, "result": result, "results": table.results, "campaign": table.campaign,
            })
        }
        Err(refusal) => json!({
            "ok": false, "reason": refusal.reason, "told": refusal.told,
            "missing": refusal.missing, "campaign": campaign,
        }),
    }
}

/// A new campaign from a scenario `scenario`, with the ruleset's `rules`.
fn begin(request: &Value) -> Value {
    let id = raw_text(&request["id"]);
    match start::campaign(
        &request["scenario"],
        &request["rules"],
        &id,
        request["seed"].as_i64(),
    ) {
        Ok(campaign) => {
            let mut table = Table::new(campaign.clone(), request["rules"]["profile"].clone());
            start::open(&mut table);
            json!({"ok": true, "campaign": campaign, "opened": table.campaign})
        }
        Err(refusal) => {
            json!({"ok": false, "missing": refusal.missing, "reason": refusal.reason})
        }
    }
}

fn perform(table: &mut Table, spec: &Value) -> Play<Value> {
    let actor = &either(raw_text(&spec["actor"]), "pc");
    let word = |key: &str| raw_text(&spec[key]);
    let kind = raw_text(&spec["type"]);
    if table.pooled() {
        // These saves pin the rules their dice are spent by.
        if table.pool_pin().is_none() {
            return missing("a save from before its dice were pinned");
        }
        match kind.as_str() {
            "roll_round" => return table.roll_round(spec),
            "spend_face" => return table.spend_face(spec),
            "strike" => return table.strike(spec),
            "study" => return table.study(spec),
            "recall" => return table.recall(spec),
            "use_ability" => return table.use_ability(spec),
            "improvise" => return table.improvise(spec),
            "quilp_bargain" => return table.keep_bargain(spec),
            "cure" => return table.cure(actor, &word("item")),
            _ => {}
        }
    }
    match kind.as_str() {
        // How the desk words and shows something that has already happened.
        "words" => Ok(json!({
            "line": lines::line(&spec["result"]),
            "theater": theater::shown(&spec["result"], &word("family")),
            "incoming": theater::incoming(&spec["result"], &word("family"), &spec["pool"]),
        })),
        "glance" => table.glance(actor),
        "examine" => table.examine(actor, &word("feature")),
        "take" => table.take(actor, &word("item")),
        "read" => table.read(actor, &word("item")),
        "talk" => {
            let topic = spec["topic"].as_str().unwrap_or("ask");
            table.talk(actor, topic, &word("ability"))
        }
        "set_vitals" => table.set_vitals(actor, &spec["hp"], &spec["sanity"]),
        "level_up" => table.level_up(
            actor,
            whole(&spec["hp_points"]),
            whole(&spec["sanity_points"]),
        ),
        "set_dice" => table.set_dice(actor, &spec["dice"]),
        "accept_dice" => table.accept_dice(actor),
        "choose_character" => table.choose_character(spec),
        "look" => table.look(actor),
        "force_exit" => table.force_exit(actor, &word("location"), &spec["spend"]),
        "depart" => table.depart(actor),
        "remain" => table.remain(actor),
        "move" => table.travel(actor, &word("location")),
        "review_journal" => table
            .review_journal(actor, &word("item"))
            .map(|()| Value::Null),
        "note" => {
            table.note_mentions(actor, &word("said"));
            table.places_mentioned(actor, &word("said"));
            Ok(Value::Null)
        }
        "screen" => {
            let mut shown = table.screen(actor, truthy(&spec["gm"]));
            shown["authored"] = match table.book() {
                Some(_) => table.book_panel(actor)?,
                None => Value::Null,
            };
            Ok(shown)
        }
        "kernel_action" => table.book_action(spec),
        "advance_turn" => table.end_turn(spec),
        "procedure_answer" | "procedure_cancel" => table.answer_book(),
        "roll" => table.free_roll(spec),
        "attack" => table.attack(spec),
        "resolve" => table.resolve_blow(actor, &spec["command_id"]),
        "react" => table.react(actor, &word("reaction"), &spec["command_id"]),
        "damage" => {
            let hp = table.damage(&word("target"), whole(&spec["amount"]), &spec["source"])?;
            Ok(json!({"kind": "damage", "new_hp": hp}))
        }
        "heal" => {
            let hp = table.heal(&word("target"), whole(&spec["amount"]), &spec["source"])?;
            Ok(json!({"kind": "heal", "new_hp": hp}))
        }
        "equip" => table.equip(actor, &word("item"), spec),
        "unequip" => table.unequip(actor, &word("item")),
        "extinguish" => table.extinguish(actor, &word("item")),
        "relight" => table.relight(actor, &word("item")),
        "transfer" => table.transfer(&word("from"), &word("to"), &word("item")),
        "objective" => Ok(table.objective(spec)),
        "condition" => table.condition(spec),
        "fact" => {
            let known: Vec<String> = ids(&spec["known_by"]);
            let known: Vec<&str> = known.iter().map(String::as_str).collect();
            table.fact(&either(word("kind"), "world"), &word("text"), &known);
            Ok(json!({"kind": "fact"}))
        }
        "check" => table.check(spec),
        "system_check" => table.system_check(spec, None),
        "opposed" => table.opposed(spec),
        "defence" => table.defence(spec),
        "damage_bonus" | "insanity" | "skill_tick" | "chase" | "stress" | "absorb"
        | "consequence" | "concede" | "taken_out" | "aspects" => table.protocol(&kind, spec),
        _ if table.debates_with(&kind) => table.debate_move(actor, &kind, spec),
        _ if debate::is_move(&kind) => refuse("Quorum moves require the Quorum ruleset"),
        _ if provider::KNOWN_ACTION_TYPES.contains(&kind.as_str())
            || LATER.contains(&kind.as_str()) =>
        {
            missing(&format!("the action {kind}"))
        }
        _ => refuse(format!("Unknown action type: {}", quoted(&kind))),
    }
}
