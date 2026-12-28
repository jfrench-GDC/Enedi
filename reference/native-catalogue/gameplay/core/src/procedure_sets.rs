//! Generated procedure documents for a ruleset profile.
//!
//! An authored document still wins. Catalogue names stay in [`crate::catalogues`].

use crate::catalogues::{self, ProcedureFamily};
use crate::store::python_stored_json;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The procedure document for this ruleset, or `None` when it has no rules to run.
pub fn for_profile(profile: &Value) -> Option<Value> {
    if !profile.is_object() {
        return None;
    }
    let family = catalogues::procedure_family(profile);
    let built = annotate(build(profile, family), family);
    built.map(|document| attach(document, profile))
}

/// Reference procedures the engine still runs outside the compiled document.
pub fn mechanic_catalogue(profile: &Value) -> Value {
    if !profile.is_object() {
        return json!([]);
    }
    let family = catalogues::procedure_family(profile);
    let runnable = runnable_ids(profile);
    if family == ProcedureFamily::Dice {
        json!(dice_catalogue(&runnable))
    } else {
        json!(module_catalogue(family, &runnable))
    }
}

fn build(profile: &Value, family: ProcedureFamily) -> Option<Value> {
    if family == ProcedureFamily::Storyteller {
        return Some(storyteller_document(
            profile.get("rules").unwrap_or(&json!({})),
        ));
    }
    if family == ProcedureFamily::Blank && profile.get("kernels").is_some_and(Value::is_object) {
        let built = kernel_set(profile);
        return if built.as_object().is_some_and(|map| map.is_empty()) {
            None
        } else {
            Some(built)
        };
    }
    Some(match family {
        ProcedureFamily::Dice => dice_set(profile),
        ProcedureFamily::Ember => ember_set(),
        ProcedureFamily::Brp => brp_set(profile),
        ProcedureFamily::D20 => d20_set(),
        ProcedureFamily::Fifth => fifth_set(),
        ProcedureFamily::Fourth => fourth_set(),
        ProcedureFamily::Osr => osr_set(),
        ProcedureFamily::Tiny => tiny_set(),
        ProcedureFamily::Gumshoe => gumshoe_set(),
        ProcedureFamily::Gurps => gurps_set(),
        ProcedureFamily::Ore => ore_set(),
        ProcedureFamily::Fitd => fitd_set(),
        ProcedureFamily::Fate => fate_set(profile),
        ProcedureFamily::Amber => amber_set(),
        ProcedureFamily::Pool => pool_set(profile),
        ProcedureFamily::Quorum => quorum_set(profile),
        ProcedureFamily::Icrpg => icrpg_set(),
        _ => return None,
    })
}

fn dice_set(profile: &Value) -> Value {
    let reactions = rule_int(profile, "reactions_per_round", 1).max(1);
    let labels = catalogues::procedure_point_labels();
    let ids = catalogues::procedure_point_ids();
    let mut resources = Vec::new();
    for (id, label) in ids.iter().zip(labels.iter()) {
        resources.push(resource(id, label, 0, 40, 0));
    }
    resources.push(resource("sanity", "Sanity", 0, 40, 10));
    resources.push(resource("reaction", "Reactions", 0, reactions, reactions));
    let opening = construct(
        "open_pool",
        "Open the pool",
        vec![
            adjust_set("brawn", "input.brawn"),
            adjust_set("finesse", "input.finesse"),
            adjust_set("vision", "input.vision"),
            adjust_set("insight", "input.insight"),
            json!({"op": "adjust", "resource": "reaction", "set": {"lit": reactions}}),
        ],
        inputs_n(&["brawn", "finesse", "vision", "insight"]),
        vec![],
        None,
    );
    let toll = construct(
        "sanity_toll",
        "Place toll",
        vec![json!({"op": "adjust", "resource": "sanity", "amount": {"lit": -1}})],
        vec![],
        vec![],
        None,
    );
    let gate_inputs = inputs_e(&[
        ("dc", "number"),
        ("proficiency", "number"),
        ("partial", "number"),
        ("environment", "number"),
        ("resist", "number"),
        ("choice", "number"),
        ("per_point", "number"),
        ("spent", "number"),
        ("excess", "number"),
        ("omen", "number"),
        ("ability", "entity"),
        ("tag", "entity"),
    ]);
    let gate_params = json!({
        "dc": "in", "proficiency": "in", "partial": "in", "environment": "in",
        "resist": "in", "choice": "in", "per_point": "in", "spent": "in",
        "excess": "in", "omen": "in", "ability": "in", "tag": "in",
    });
    let family = catalogues::procedure_family_name(ProcedureFamily::Dice);
    let gate = proc_call(
        "gate",
        "Situational check",
        family,
        "gate",
        json!(1),
        20,
        gate_inputs.clone(),
        gate_params.clone(),
        None,
        None,
    );
    let check = proc_call(
        "check",
        "Ability check",
        family,
        "check",
        json!(1),
        20,
        inputs_n(&["modifier", "dc"]),
        json!({"modifier": "in", "dc": "in"}),
        None,
        None,
    );
    let attack = proc_call(
        "attack",
        "Attack",
        family,
        "attack",
        json!(1),
        20,
        inputs_n(&["to_hit", "ac"]),
        json!({"to_hit": "in", "ac": "in"}),
        None,
        None,
    );
    let mut boss = proc_call(
        "boss_attack",
        "Boss attack",
        family,
        "boss",
        json!(2),
        20,
        inputs_n(&["to_hit", "ac"]),
        json!({"to_hit": "in", "ac": "in"}),
        None,
        None,
    );
    push_step(
        &mut boss,
        json!({"op": "set", "name": "table", "type": "number", "value": {"read": "die", "reading": "sum"}}),
    );
    push_output(&mut boss, json!({"name": "table", "type": "number"}));
    let mut counter_inputs = gate_inputs;
    counter_inputs.extend(inputs_n(&[
        "spend_brawn",
        "spend_finesse",
        "spend_vision",
        "spend_insight",
    ]));
    let mut counter = proc_call(
        "counter",
        "Counter",
        family,
        "gate",
        json!(1),
        20,
        counter_inputs,
        gate_params,
        None,
        Some(json!([{"resource": "reaction", "amount": 1}])),
    );
    if let Some(steps) = counter.get_mut("steps").and_then(Value::as_array_mut) {
        for (index, attr) in ids.iter().enumerate() {
            steps.insert(
                index,
                json!({
                    "op": "adjust",
                    "resource": attr,
                    "amount": {"calc": "sub", "of": [{"lit": 0}, {"ref": format!("input.spend_{attr}")}]},
                }),
            );
        }
    }
    document(
        vec![opening, check, gate, attack, boss, toll, counter],
        "dicebound-full-1",
        Some(resources),
        None,
        None,
        None,
        None,
    )
}

fn ember_set() -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Ember);
    document(
        vec![
            proc_call(
                "check",
                "Ability check",
                family,
                "check",
                json!(1),
                20,
                inputs_n(&["modifier", "dc"]),
                json!({"modifier": "in", "dc": "in"}),
                None,
                None,
            ),
            proc_call(
                "attack",
                "Attack",
                family,
                "attack",
                json!(1),
                20,
                inputs_n(&["to_hit", "ac"]),
                json!({"to_hit": "in", "ac": "in"}),
                None,
                None,
            ),
        ],
        "ember-full-1",
        Some(vec![resource("hp", "Hit points", 0, 999, 10)]),
        None,
        None,
        None,
        None,
    )
}

fn brp_set(profile: &Value) -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Brp);
    let tuned = json!({
        "critical_roll": rule_or(profile, "critical_roll", 1),
        "fumble_roll": rule_or(profile, "fumble_roll", 100),
        "fumble_from": rule_or(profile, "fumble_from", 96),
        "fumble_below": rule_or(profile, "fumble_below", 50),
        "hard_div": rule_or(profile, "hard_divisor", 2),
        "extreme_div": rule_or(profile, "extreme_divisor", 5),
    });
    let mut check_params = json!({"value": "in", "difficulty": "in"});
    if let (Some(map), Some(extra)) = (check_params.as_object_mut(), tuned.as_object()) {
        for (key, value) in extra {
            map.insert(key.clone(), value.clone());
        }
    }
    document(
        vec![
            proc_call(
                "check",
                "Percentile check",
                family,
                "check",
                json!(1),
                100,
                inputs_e(&[("value", "number"), ("difficulty", "entity")]),
                check_params,
                None,
                None,
            ),
            proc_call(
                "bonus_die",
                "Bonus die",
                family,
                "bonus",
                json!(0),
                20,
                inputs_n(&["tens", "extra"]),
                json!({"tens": "in", "extra": "in"}),
                None,
                None,
            ),
            proc_call(
                "penalty_die",
                "Penalty die",
                family,
                "penalty",
                json!(0),
                20,
                inputs_n(&["tens", "extra"]),
                json!({"tens": "in", "extra": "in"}),
                None,
                None,
            ),
            proc_call(
                "opposed",
                "Opposed roll",
                family,
                "opposed",
                json!(0),
                20,
                inputs_e(&[
                    ("a_level", "entity"),
                    ("a_value", "number"),
                    ("a_roll", "number"),
                    ("b_level", "entity"),
                    ("b_value", "number"),
                    ("b_roll", "number"),
                ]),
                ins(&[
                    "a_level", "a_value", "a_roll", "b_level", "b_value", "b_roll",
                ]),
                None,
                None,
            ),
            proc_call(
                "defence",
                "Dodge or fight back",
                family,
                "defence",
                json!(0),
                20,
                inputs_e(&[
                    ("a_level", "entity"),
                    ("a_value", "number"),
                    ("a_roll", "number"),
                    ("b_level", "entity"),
                    ("b_value", "number"),
                    ("b_roll", "number"),
                    ("mode", "entity"),
                ]),
                ins(&[
                    "a_level", "a_value", "a_roll", "b_level", "b_value", "b_roll", "mode",
                ]),
                None,
                None,
            ),
            proc_call(
                "damage_bonus",
                "Damage bonus",
                family,
                "damage_bonus",
                json!(0),
                20,
                inputs_n(&["strength", "size"]),
                json!({"strength": "in", "size": "in"}),
                None,
                None,
            ),
            proc_call(
                "temporary_insanity",
                "Temporary insanity",
                family,
                "temporary_insanity",
                json!(0),
                20,
                inputs_n(&["loss"]),
                json!({"loss": "in"}),
                None,
                None,
            ),
            proc_call(
                "indefinite_insanity",
                "Indefinite insanity",
                family,
                "indefinite_insanity",
                json!(0),
                20,
                inputs_n(&["day_loss", "current"]),
                json!({"day_loss": "in", "current": "in"}),
                None,
                None,
            ),
            proc_call(
                "skill_tick",
                "Skill improvement check",
                family,
                "skill_tick",
                json!(1),
                100,
                inputs_n(&["skill"]),
                json!({"skill": "in"}),
                None,
                None,
            ),
            proc_call(
                "skill_gain",
                "Skill improvement gain",
                family,
                "skill_gain",
                json!(1),
                10,
                vec![],
                json!({}),
                None,
                None,
            ),
        ],
        "brp-full-1",
        Some(vec![
            resource("sanity", "Sanity", 0, 99, 50),
            resource("luck", "Luck", 0, 99, 50),
        ]),
        Some(vec![track("hp", "Hit points", 0, 20, 10)]),
        None,
        None,
        None,
    )
}

fn d20_set() -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::D20);
    let both = json!({"modifier": "in", "dc": "in"});
    document(
        vec![
            simple(
                family,
                "check",
                "Check",
                "check",
                1,
                20,
                &["modifier", "dc"],
                both.clone(),
            ),
            simple(
                family,
                "save",
                "Saving throw",
                "save",
                1,
                20,
                &["modifier", "dc"],
                both,
            ),
            simple(
                family,
                "attack",
                "Attack",
                "attack",
                1,
                20,
                &["modifier", "ac", "confirm", "threat"],
                ins(&["modifier", "ac", "confirm", "threat"]),
            ),
            simple(
                family,
                "confirm",
                "Confirm a critical",
                "confirm",
                1,
                20,
                &["modifier", "ac"],
                ins(&["modifier", "ac"]),
            ),
            simple(
                family,
                "take10",
                "Take 10",
                "take10",
                0,
                20,
                &["modifier", "dc"],
                ins(&["modifier", "dc"]),
            ),
            simple(
                family,
                "take20",
                "Take 20",
                "take20",
                0,
                20,
                &["modifier", "dc"],
                ins(&["modifier", "dc"]),
            ),
            simple(
                family,
                "damage",
                "Damage",
                "damage",
                0,
                20,
                &["dice", "modifier", "multiply"],
                ins(&["dice", "modifier", "multiply"]),
            ),
            simple(
                family,
                "initiative",
                "Initiative",
                "initiative",
                1,
                20,
                &["modifier"],
                ins(&["modifier"]),
            ),
            proc_call(
                "opportunity",
                "Attack of opportunity",
                family,
                "opportunity",
                json!(0),
                20,
                inputs_e(&[("leaving", "boolean"), ("casting", "boolean")]),
                json!({"leaving": "in", "casting": "in"}),
                None,
                None,
            ),
            simple(
                family,
                "hit_points",
                "Hit points",
                "hit_points",
                0,
                20,
                &["current"],
                ins(&["current"]),
            ),
            simple(
                family,
                "ability_mod",
                "Ability modifier",
                "ability_mod",
                0,
                20,
                &["score"],
                ins(&["score"]),
            ),
        ],
        "d20-full-1",
        None,
        None,
        None,
        None,
        None,
    )
}

fn fifth_set() -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Fifth);
    let both = json!({"modifier": "in", "dc": "in"});
    let attack = ins(&["modifier", "ac"]);
    document(
        vec![
            simple(
                family,
                "check",
                "Check",
                "check",
                1,
                20,
                &["modifier", "dc"],
                both.clone(),
            ),
            simple(
                family,
                "check_advantage",
                "Check with advantage",
                "check_advantage",
                2,
                20,
                &["modifier", "dc"],
                both.clone(),
            ),
            simple(
                family,
                "check_disadvantage",
                "Check with disadvantage",
                "check_disadvantage",
                2,
                20,
                &["modifier", "dc"],
                both,
            ),
            simple(
                family,
                "attack",
                "Attack",
                "attack",
                1,
                20,
                &["modifier", "ac"],
                attack.clone(),
            ),
            simple(
                family,
                "attack_advantage",
                "Attack with advantage",
                "attack_advantage",
                2,
                20,
                &["modifier", "ac"],
                attack.clone(),
            ),
            simple(
                family,
                "attack_disadvantage",
                "Attack with disadvantage",
                "attack_disadvantage",
                2,
                20,
                &["modifier", "ac"],
                attack,
            ),
            proc_call(
                "damage",
                "Damage",
                family,
                "damage",
                json!(0),
                20,
                inputs_e(&[
                    ("dice", "number"),
                    ("modifier", "number"),
                    ("critical", "boolean"),
                ]),
                ins(&["dice", "modifier", "critical"]),
                None,
                None,
            ),
            proc_call(
                "death_save",
                "Death saving throw",
                family,
                "death",
                json!(1),
                20,
                vec![],
                json!({}),
                None,
                None,
            ),
            simple(
                family,
                "concentration",
                "Concentration",
                "concentration",
                1,
                20,
                &["modifier", "damage"],
                ins(&["modifier", "damage"]),
            ),
            simple(
                family,
                "ability_mod",
                "Ability modifier",
                "ability_mod",
                0,
                20,
                &["score"],
                ins(&["score"]),
            ),
            simple(
                family,
                "proficiency",
                "Proficiency bonus",
                "proficiency",
                0,
                20,
                &["level"],
                ins(&["level"]),
            ),
        ],
        "fifth-full-1",
        None,
        None,
        None,
        None,
        None,
    )
}

fn fourth_set() -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Fourth);
    document(
        vec![
            proc_call(
                "attack",
                "Attack",
                family,
                "attack",
                json!(1),
                20,
                inputs_e(&[
                    ("bonus", "number"),
                    ("defence", "number"),
                    ("degrees", "boolean"),
                ]),
                ins(&["bonus", "defence", "degrees"]),
                None,
                None,
            ),
            proc_call(
                "skill",
                "Skill check",
                family,
                "skill",
                json!(1),
                20,
                inputs_e(&[
                    ("bonus", "number"),
                    ("dc", "number"),
                    ("degrees", "boolean"),
                ]),
                ins(&["bonus", "dc", "degrees"]),
                None,
                None,
            ),
            proc_call(
                "draw_steel",
                "Draw Steel tier",
                family,
                "draw_steel",
                json!(2),
                10,
                vec![],
                json!({}),
                None,
                None,
            ),
            simple(
                family,
                "trespasser",
                "Trespasser sparks",
                "trespasser",
                0,
                20,
                &["margin"],
                ins(&["margin"]),
            ),
            simple(
                family,
                "spend_surge",
                "Spend a surge",
                "spend_surge",
                0,
                20,
                &["hp", "max_hp", "surges"],
                ins(&["hp", "max_hp", "surges"]),
            ),
            simple(
                family,
                "bloodied",
                "Bloodied",
                "bloodied",
                0,
                20,
                &["hp", "max_hp"],
                ins(&["hp", "max_hp"]),
            ),
            simple(
                family,
                "surge_heal",
                "Surge value",
                "surge_heal",
                0,
                20,
                &["max_hp"],
                ins(&["max_hp"]),
            ),
            simple(
                family,
                "half_level",
                "Half level",
                "half_level",
                0,
                20,
                &["level"],
                ins(&["level"]),
            ),
            simple(
                family,
                "attack_bonus",
                "Attack bonus",
                "attack_bonus",
                0,
                20,
                &["modifier", "level"],
                ins(&["modifier", "level"]),
            ),
            simple(
                family,
                "skill_challenge",
                "Skill challenge",
                "skill_challenge",
                0,
                20,
                &["successes", "failures", "need", "fail_at"],
                ins(&["successes", "failures", "need", "fail_at"]),
            ),
            proc_call(
                "turn",
                "Turn",
                family,
                "turn",
                json!(0),
                20,
                inputs_e(&[("style", "entity")]),
                ins(&["style"]),
                None,
                None,
            ),
        ],
        "fourth-full-1",
        Some(vec![resource("surge", "Surges", 0, 12, 2)]),
        None,
        None,
        None,
        None,
    )
}

fn osr_set() -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Osr);
    document(
        vec![
            simple(
                family,
                "attack",
                "Attack",
                "attack",
                1,
                20,
                &["bonus", "target"],
                ins(&["bonus", "target"]),
            ),
            simple(
                family,
                "save",
                "Saving throw",
                "save",
                1,
                20,
                &["target"],
                ins(&["target"]),
            ),
            simple(
                family,
                "chance",
                "Dungeon chance",
                "chance",
                1,
                6,
                &["succeed_on"],
                ins(&["succeed_on"]),
            ),
            simple(
                family,
                "thief",
                "Thief skill",
                "thief",
                1,
                100,
                &["percent"],
                ins(&["percent"]),
            ),
            proc_call(
                "reaction",
                "Reaction",
                family,
                "reaction",
                json!(2),
                6,
                vec![],
                json!({}),
                None,
                None,
            ),
            simple(
                family,
                "morale",
                "Morale",
                "morale",
                2,
                6,
                &["score"],
                ins(&["score"]),
            ),
            proc_call(
                "initiative",
                "Initiative",
                family,
                "initiative",
                json!(2),
                6,
                vec![],
                json!({}),
                None,
                None,
            ),
            simple(
                family,
                "exploration",
                "Exploration turn",
                "exploration",
                0,
                20,
                &["turn"],
                ins(&["turn"]),
            ),
            simple(
                family,
                "torch",
                "Torch clock",
                "torch",
                0,
                20,
                &["burned", "capacity"],
                ins(&["burned", "capacity"]),
            ),
            simple(
                family,
                "wandering",
                "Wandering monsters",
                "wandering",
                1,
                6,
                &["turn"],
                ins(&["turn"]),
            ),
        ],
        "osr-full-1",
        None,
        None,
        None,
        None,
        None,
    )
}

fn tiny_set() -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Tiny);
    let focus = inputs_e(&[("focus", "boolean")]);
    document(
        vec![
            proc_call(
                "test",
                "Test",
                family,
                "test",
                json!(2),
                6,
                focus.clone(),
                json!({"focus": "in"}),
                None,
                None,
            ),
            proc_call(
                "focus",
                "Focused test",
                family,
                "focus",
                json!(2),
                6,
                vec![],
                json!({}),
                None,
                None,
            ),
            proc_call(
                "advantage",
                "Advantage",
                family,
                "advantage",
                json!(3),
                6,
                focus.clone(),
                json!({"focus": "in"}),
                None,
                None,
            ),
            proc_call(
                "disadvantage",
                "Disadvantage",
                family,
                "disadvantage",
                json!(1),
                6,
                focus.clone(),
                json!({"focus": "in"}),
                None,
                None,
            ),
            proc_call(
                "evade",
                "Evade",
                family,
                "evade",
                json!(2),
                6,
                focus,
                json!({"focus": "in"}),
                None,
                None,
            ),
        ],
        "tiny-full-1",
        None,
        None,
        None,
        None,
        None,
    )
}

fn gumshoe_set() -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Gumshoe);
    document(
        vec![
            simple(
                family,
                "clue",
                "Investigative clue",
                "clue",
                0,
                20,
                &["rating", "spend"],
                ins(&["rating", "spend"]),
            ),
            simple(
                family,
                "test",
                "General test",
                "test",
                1,
                6,
                &["spend", "difficulty"],
                ins(&["spend", "difficulty"]),
            ),
            simple(
                family,
                "contest",
                "Contest",
                "contest",
                2,
                6,
                &["spend", "other_spend", "difficulty"],
                ins(&["spend", "other_spend", "difficulty"]),
            ),
            simple(
                family,
                "damage",
                "Damage",
                "damage",
                1,
                6,
                &["modifier"],
                ins(&["modifier"]),
            ),
            simple(
                family,
                "health",
                "Health",
                "health",
                0,
                20,
                &["current"],
                ins(&["current"]),
            ),
            simple(
                family,
                "stability",
                "Stability",
                "stability",
                0,
                20,
                &["current"],
                ins(&["current"]),
            ),
        ],
        "gumshoe-full-1",
        Some(vec![
            resource("stability", "Stability", -12, 12, 4),
            resource("health", "Health", -12, 12, 4),
        ]),
        None,
        None,
        None,
        None,
    )
}

fn gurps_set() -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Gurps);
    document(
        vec![
            simple(
                family,
                "success",
                "Success roll",
                "success",
                3,
                6,
                &["skill"],
                ins(&["skill"]),
            ),
            simple(
                family,
                "contest",
                "Quick contest",
                "contest",
                6,
                6,
                &["a_skill", "b_skill"],
                ins(&["a_skill", "b_skill"]),
            ),
            proc_call(
                "defense",
                "Active defense",
                family,
                "defense",
                json!(3),
                6,
                inputs_e(&[("score", "number"), ("kind", "entity")]),
                ins(&["score", "kind"]),
                None,
                None,
            ),
            proc_call(
                "damage",
                "Damage after DR",
                family,
                "damage",
                json!(0),
                20,
                inputs_e(&[("damage", "number"), ("dr", "number"), ("wound", "entity")]),
                ins(&["damage", "dr", "wound"]),
                None,
                None,
            ),
            simple(
                family,
                "hit_points",
                "Hit points",
                "hit_points",
                0,
                20,
                &["hp", "max_hp"],
                ins(&["hp", "max_hp"]),
            ),
            simple(
                family,
                "fatigue",
                "Fatigue",
                "fatigue",
                0,
                20,
                &["fp", "cost"],
                ins(&["fp", "cost"]),
            ),
        ],
        "gurps-full-1",
        None,
        None,
        None,
        None,
        None,
    )
}

fn ore_set() -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Ore);
    document(
        vec![
            proc_call(
                "resolve",
                "Read sets",
                family,
                "resolve",
                json!({"ref": "input.dice"}),
                10,
                inputs_n(&["dice", "difficulty"]),
                json!({"difficulty": "in"}),
                None,
                None,
            ),
            proc_call(
                "strike",
                "Strike",
                family,
                "strike",
                json!({"ref": "input.dice"}),
                10,
                inputs_n(&["dice", "difficulty"]),
                json!({"difficulty": "in"}),
                None,
                None,
            ),
            simple(
                family,
                "pool",
                "Pool size",
                "pool",
                0,
                20,
                &["stat", "skill", "penalty"],
                ins(&["stat", "skill", "penalty"]),
            ),
            simple(
                family,
                "location",
                "Hit location",
                "location",
                0,
                20,
                &["height"],
                ins(&["height"]),
            ),
            proc_call(
                "shock",
                "Shock",
                family,
                "shock",
                json!(0),
                20,
                inputs_e(&[
                    ("location", "entity"),
                    ("boxes", "number"),
                    ("shock", "number"),
                    ("killing", "number"),
                    ("amount", "number"),
                ]),
                ins(&["location", "boxes", "shock", "killing", "amount"]),
                None,
                None,
            ),
            proc_call(
                "killing",
                "Killing",
                family,
                "killing",
                json!(0),
                20,
                inputs_e(&[
                    ("location", "entity"),
                    ("boxes", "number"),
                    ("shock", "number"),
                    ("killing", "number"),
                    ("amount", "number"),
                ]),
                ins(&["location", "boxes", "shock", "killing", "amount"]),
                None,
                None,
            ),
        ],
        "ore-full-1",
        None,
        None,
        None,
        None,
        None,
    )
}

fn fitd_set() -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Fitd);
    let dice = json!({"ref": "input.dice"});
    document(
        vec![
            proc_call(
                "action",
                "Action roll",
                family,
                "action",
                dice.clone(),
                6,
                inputs_e(&[
                    ("dice", "number"),
                    ("rating", "number"),
                    ("extra", "number"),
                    ("position", "entity"),
                    ("effect", "entity"),
                ]),
                json!({"rating": "in", "extra": "in", "position": "in", "effect": "in"}),
                None,
                None,
            ),
            proc_call(
                "resist",
                "Resistance roll",
                family,
                "resist",
                dice.clone(),
                6,
                inputs_n(&["dice", "rating"]),
                json!({"rating": "in"}),
                None,
                None,
            ),
            proc_call(
                "fortune",
                "Fortune roll",
                family,
                "fortune",
                dice,
                6,
                inputs_e(&[("dice", "number"), ("zero", "boolean")]),
                json!({"zero": "in"}),
                None,
                None,
            ),
            simple(
                family,
                "stress",
                "Stress",
                "stress",
                0,
                20,
                &["current", "amount"],
                ins(&["current", "amount"]),
            ),
            simple(
                family,
                "push",
                "Push yourself",
                "push",
                0,
                20,
                &["current"],
                ins(&["current"]),
            ),
            simple(
                family,
                "assist",
                "Assist",
                "assist",
                0,
                20,
                &["current"],
                ins(&["current"]),
            ),
            simple(
                family,
                "harm",
                "Harm",
                "harm",
                0,
                20,
                &["level"],
                ins(&["level"]),
            ),
            proc_call(
                "clock",
                "Clock ticks",
                family,
                "clock",
                json!(0),
                20,
                inputs_e(&[("effect", "entity"), ("critical", "boolean")]),
                json!({"effect": "in", "critical": "in"}),
                None,
                None,
            ),
            simple(
                family,
                "heat",
                "Heat",
                "heat",
                0,
                20,
                &["current", "amount"],
                ins(&["current", "amount"]),
            ),
            proc_call(
                "bargain",
                "Devil's bargain",
                family,
                "bargain",
                json!(0),
                20,
                vec![],
                json!({}),
                None,
                None,
            ),
            proc_call(
                "xp",
                "Experience mark",
                family,
                "xp",
                json!(0),
                20,
                inputs_e(&[("position", "entity"), ("trigger", "boolean")]),
                json!({"position": "in", "trigger": "in"}),
                None,
                None,
            ),
        ],
        "fitd-full-1",
        Some(vec![resource("stress", "Stress", 0, 9, 0)]),
        None,
        None,
        None,
        None,
    )
}

fn fate_set(profile: &Value) -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Fate);
    let token = catalogues::procedure_fate_token(profile);
    let roll_in = inputs_n(&["skill", "opposition"]);
    let roll_params = ins(&["skill", "opposition"]);
    let cost = Some(json!([{"resource": family, "amount": 1}]));
    document(
        vec![
            proc_call(
                "roll",
                "4dF",
                family,
                "roll",
                json!(4),
                3,
                roll_in.clone(),
                roll_params.clone(),
                None,
                None,
            ),
            proc_call(
                "invoke",
                "Invoke for +2",
                family,
                "invoke",
                json!(4),
                3,
                roll_in.clone(),
                roll_params.clone(),
                None,
                cost.clone(),
            ),
            proc_call(
                "reroll",
                "Invoke to reroll",
                family,
                "reroll",
                json!(4),
                3,
                roll_in,
                roll_params,
                None,
                cost,
            ),
            simple(
                family,
                "stress",
                "Absorb stress",
                "stress",
                0,
                20,
                &["amount"],
                ins(&["amount"]),
            ),
            simple(
                family,
                "absorb",
                "Absorb a hit",
                "absorb",
                0,
                20,
                &["shifts"],
                ins(&["shifts"]),
            ),
            proc_call(
                "consequence",
                "Consequence",
                family,
                "consequence",
                json!(0),
                20,
                inputs_e(&[("severity", "entity")]),
                ins(&["severity"]),
                None,
                None,
            ),
            proc_call(
                "concede",
                "Concede",
                family,
                "concede",
                json!(0),
                20,
                inputs_e(&[("before", "boolean")]),
                ins(&["before"]),
                None,
                None,
            ),
            simple(
                family,
                "taken_out",
                "Taken out",
                "taken_out",
                0,
                20,
                &["shifts"],
                ins(&["shifts"]),
            ),
        ],
        "fate-full-1",
        Some(vec![resource(family, token, 0, 10, 3)]),
        None,
        None,
        None,
        None,
    )
}

fn amber_set() -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Amber);
    document(
        vec![
            proc_call(
                "compare",
                "Rank contest",
                family,
                "compare",
                json!(0),
                20,
                inputs_e(&[
                    ("left", "number"),
                    ("right", "number"),
                    ("attribute", "entity"),
                    ("footing", "boolean"),
                ]),
                ins(&["left", "right", "attribute", "footing"]),
                None,
                None,
            ),
            proc_call(
                "footing",
                "Change the footing",
                family,
                "footing",
                json!(0),
                20,
                inputs_e(&[
                    ("left", "number"),
                    ("right", "number"),
                    ("attribute", "entity"),
                    ("tactic", "entity"),
                ]),
                ins(&["left", "right", "attribute", "tactic"]),
                None,
                None,
            ),
            simple(
                family,
                "endurance",
                "Endurance",
                "endurance",
                0,
                20,
                &["left", "right"],
                ins(&["left", "right"]),
            ),
            simple(
                family,
                "stuff",
                "Stuff",
                "stuff",
                0,
                20,
                &["stuff"],
                ins(&["stuff"]),
            ),
        ],
        "amber-full-1",
        None,
        None,
        None,
        None,
        None,
    )
}

fn pool_set(profile: &Value) -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Pool);
    let sides = rule_or(profile, "die_sides", 6);
    let success_on = rule_or(profile, "success_on", 6);
    let need = rule_or(profile, "need", 1);
    let read = profile
        .get("rules")
        .and_then(|rules| rules.get("read"))
        .and_then(Value::as_str)
        .unwrap_or("count");
    let mut push = proc_call(
        "push",
        "Push",
        family,
        "push",
        json!({"ref": "input.dice"}),
        sides,
        inputs_n(&["dice", "kept"]),
        json!({"kept": "in", "success_on": success_on, "need": need}),
        None,
        None,
    );
    if let Some(steps) = push.get_mut("steps").and_then(Value::as_array_mut) {
        steps.insert(
            0,
            json!({"op": "adjust", "track": "attribute_damage", "amount": {"lit": 1}}),
        );
    }
    document(
        vec![
            proc_call(
                "test",
                "Skill test",
                family,
                "roll",
                json!({"ref": "input.pool"}),
                sides,
                inputs_n(&["pool"]),
                json!({"sides": sides, "success_on": success_on, "need": need, "read": read}),
                None,
                None,
            ),
            push,
        ],
        "pool-full-1",
        None,
        Some(vec![track("attribute_damage", "Attribute damage", 0, 5, 0)]),
        None,
        None,
        None,
    )
}

fn quorum_set(profile: &Value) -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Quorum);
    let protocol = profile
        .pointer("/kernels/protocol")
        .cloned()
        .unwrap_or_else(default_protocol);
    let moves = protocol
        .get("moves")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| {
            default_protocol()
                .get("moves")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        });
    let lose = protocol.get("lose").cloned().unwrap_or_else(|| json!({}));
    let drift_at = lose.get("drift_gte").and_then(Value::as_i64).unwrap_or(3);
    let ticks_at = lose.get("ticks_lte").and_then(Value::as_i64).unwrap_or(0);
    let win = protocol.get("win").cloned().unwrap_or_else(|| json!({}));
    let mut procedures = Vec::new();
    for mv in moves {
        if !mv.is_object() {
            continue;
        }
        let name = mv
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let cost = mv
            .pointer("/cost/Attention")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let discounts = mv.get("discounts").cloned().unwrap_or_else(|| json!({}));
        let pay = if cost > 0 {
            Some(json!([{"resource": "attention", "amount": cost}]))
        } else {
            None
        };
        if name == "retrieve" {
            procedures.push(proc_call(
                "retrieve",
                "Retrieve",
                family,
                "retrieve",
                json!(1),
                6,
                inputs_e(&[("opacity", "number"), ("bonus", "number")]),
                ins(&["opacity", "bonus"]),
                None,
                pay,
            ));
            let scout = 2;
            if scout != 0 {
                let scout_cost =
                    (cost - discounts.get("scout").and_then(Value::as_i64).unwrap_or(0)).max(0);
                procedures.push(proc_call(
                    "retrieve_scout",
                    "Retrieve (scout)",
                    family,
                    "retrieve",
                    json!(1),
                    6,
                    inputs_e(&[("opacity", "number"), ("bonus", "number")]),
                    json!({
                        "opacity": "in",
                        "bonus": {"calc": "add", "of": [{"ref": "input.bonus"}, {"lit": scout}]},
                    }),
                    None,
                    if scout_cost > 0 {
                        Some(json!([{"resource": "attention", "amount": scout_cost}]))
                    } else {
                        None
                    },
                ));
            }
        } else {
            let label = title_case(&name);
            procedures.push(construct(
                &name,
                &label,
                vec![
                    json!({"op": "set", "name": "paid", "type": "number", "value": {"lit": cost}}),
                ],
                vec![],
                vec![json!({"name": "paid", "type": "number"})],
                pay,
            ));
        }
        if let Some(map) = discounts.as_object() {
            for (role, discount) in map {
                if name == "retrieve" && role == "scout" {
                    continue;
                }
                let paid = (cost - discount.as_i64().unwrap_or(0)).max(0);
                procedures.push(construct(
                    &format!("{name}_{role}"),
                    &format!("{} ({role})", title_case(&name)),
                    vec![json!({"op": "set", "name": "paid", "type": "number", "value": {"lit": paid}})],
                    vec![],
                    vec![json!({"name": "paid", "type": "number"})],
                    if paid > 0 {
                        Some(json!([{"resource": "attention", "amount": paid}]))
                    } else {
                        None
                    },
                ));
            }
        }
    }
    procedures.push(construct(
        "cell_failed",
        "Cell failure",
        vec![json!({
            "op": "set", "name": "lost", "type": "boolean",
            "value": {"any": [
                {"calc": "gte", "of": [{"ref": "input.drift"}, {"lit": drift_at}]},
                {"calc": "lte", "of": [{"ref": "input.ticks"}, {"lit": ticks_at}]},
            ]},
        })],
        inputs_n(&["drift", "ticks"]),
        vec![json!({"name": "lost", "type": "boolean"})],
        None,
    ));
    let seals = win
        .get("min_seals")
        .cloned()
        .unwrap_or_else(|| json!("all"));
    let everyone = seals == json!("all");
    procedures.push(construct(
        "seal_rule",
        "What a lock needs",
        vec![
            json!({"op": "set", "name": "seals", "type": "number", "value": {"lit": if everyone { 0 } else { seals.as_i64().unwrap_or(0) }}}),
            json!({"op": "set", "name": "everyone", "type": "boolean", "value": {"lit": everyone, "type": "boolean"}}),
        ],
        vec![],
        vec![
            json!({"name": "seals", "type": "number"}),
            json!({"name": "everyone", "type": "boolean"}),
        ],
        None,
    ));
    let id = profile
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| catalogues::procedure_family_name(ProcedureFamily::Quorum));
    document(
        procedures,
        &format!("quorum-{id}"),
        Some(vec![resource("attention", "Attention", 0, 12, 3)]),
        Some(vec![
            track("drift", "Drift", 0, 12, 0),
            track("ticks", "Ticks", 0, 12, 6),
        ]),
        None,
        None,
        None,
    )
}

fn icrpg_set() -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Icrpg);
    document(
        vec![
            proc_call(
                "attempt",
                "Attempt",
                family,
                "attempt",
                json!(1),
                20,
                inputs_e(&[
                    ("stat", "number"),
                    ("target", "number"),
                    ("hard", "boolean"),
                    ("easy", "boolean"),
                ]),
                ins(&["stat", "target", "hard", "easy"]),
                None,
                None,
            ),
            proc_call(
                "effort",
                "Effort",
                family,
                "effort",
                json!(2),
                12,
                inputs_e(&[("bonus", "number"), ("ultimate", "boolean")]),
                ins(&["bonus", "ultimate"]),
                None,
                None,
            ),
            simple(
                family,
                "wear",
                "Wear hearts",
                "wear",
                0,
                20,
                &["hp", "amount"],
                ins(&["hp", "amount"]),
            ),
            proc_call(
                "dying",
                "Dying",
                family,
                "dying",
                json!(1),
                6,
                vec![],
                json!({}),
                None,
                None,
            ),
            proc_call(
                "timer",
                "Timer",
                family,
                "timer",
                json!(1),
                4,
                vec![],
                json!({}),
                None,
                None,
            ),
            simple(
                family,
                "tick",
                "Tick",
                "tick",
                0,
                20,
                &["remaining"],
                ins(&["remaining"]),
            ),
            proc_call(
                "distance",
                "Distance",
                family,
                "distance",
                json!(0),
                20,
                inputs_e(&[("band", "entity")]),
                ins(&["band"]),
                None,
                None,
            ),
            proc_call(
                "turn",
                "Turn move",
                family,
                "turn",
                json!(0),
                20,
                inputs_e(&[("band", "entity"), ("act", "boolean")]),
                ins(&["band", "act"]),
                None,
                None,
            ),
        ],
        "icrpg-full-1",
        None,
        None,
        None,
        None,
        None,
    )
}

fn kernel_set(profile: &Value) -> Value {
    let spec = profile.get("kernels").cloned().unwrap_or_else(|| json!({}));
    let mut resources = Vec::new();
    for row in spec
        .get("resources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(id) = row.get("id").and_then(Value::as_str) {
            resources.push(resource(
                id,
                row.get("label").and_then(Value::as_str).unwrap_or(id),
                0,
                row.get("maximum").and_then(Value::as_i64).unwrap_or(1),
                row.get("initial").and_then(Value::as_i64).unwrap_or(0),
            ));
        }
    }
    let mut tracks = Vec::new();
    for row in spec
        .get("tracks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(id) = row.get("id").and_then(Value::as_str) {
            tracks.push(track(
                id,
                row.get("label").and_then(Value::as_str).unwrap_or(id),
                0,
                row.get("maximum").and_then(Value::as_i64).unwrap_or(1),
                row.get("initial").and_then(Value::as_i64).unwrap_or(0),
            ));
        }
    }
    let procedures = kernel_actions(&spec);
    if procedures.is_empty() {
        return json!({});
    }
    let id = profile.get("id").and_then(Value::as_str).unwrap_or("rules");
    document(
        procedures,
        &format!("kernel-{id}"),
        if resources.is_empty() {
            None
        } else {
            Some(resources)
        },
        if tracks.is_empty() {
            None
        } else {
            Some(tracks)
        },
        None,
        None,
        None,
    )
}

fn kernel_actions(spec: &Value) -> Vec<Value> {
    let mut procedures = Vec::new();
    for action in spec
        .get("actions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(id) = action.get("id").and_then(Value::as_str) else {
            continue;
        };
        let pay = first_cost(action.get("cost"));
        let roll = action.get("roll").filter(|row| row.is_object());
        let mut steps = Vec::new();
        if let Some(roll) = roll {
            if roll.get("outcomes").is_some() {
                steps.push(json!({
                    "op": "roll", "as": "die", "count": {"lit": 1},
                    "sides": roll.get("sides").and_then(Value::as_i64).unwrap_or(6),
                    "mode": "sum",
                }));
                let bands: Vec<Value> = roll
                    .get("outcomes")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter(|row| row.is_object())
                    .cloned()
                    .collect();
                let mut tree = Vec::new();
                for row in bands.iter().rev() {
                    tree = vec![json!({
                        "op": "branch",
                        "when": {"all": [
                            {"calc": "gte", "of": [{"read": "die", "reading": "sum"}, {"lit": row.get("min").and_then(Value::as_i64).unwrap_or(1)}]},
                            {"calc": "lte", "of": [{"read": "die", "reading": "sum"}, {"lit": row.get("max").and_then(Value::as_i64).unwrap_or(1)}]},
                        ]},
                        "then": effect_steps(row.get("effect").unwrap_or(&json!({}))),
                        "else": tree,
                    })];
                }
                steps.extend(tree);
            } else {
                let threshold = roll.get("threshold").and_then(Value::as_i64).unwrap_or(1);
                steps.push(json!({
                    "op": "roll", "as": "die", "count": {"lit": 1},
                    "sides": roll.get("sides").and_then(Value::as_i64).unwrap_or(20),
                    "mode": "sum",
                    "against": {"lit": threshold},
                }));
                steps.push(json!({
                    "op": "set", "name": "success", "type": "boolean",
                    "value": {"calc": "gte", "of": [{"read": "die", "reading": "margin"}, {"lit": 0}]},
                }));
                let hit = effect_steps(action.get("hit").unwrap_or(&json!({})));
                if !hit.is_empty() {
                    steps.push(json!({
                        "op": "branch",
                        "when": {"ref": "success"},
                        "then": hit,
                        "else": effect_steps(action.get("miss").unwrap_or(&json!({}))),
                    }));
                }
            }
        } else {
            let hit = effect_steps(action.get("hit").unwrap_or(&json!({})));
            if hit.is_empty() {
                steps.push(
                    json!({"op": "set", "name": "done", "type": "number", "value": {"lit": 1}}),
                );
            } else {
                steps.extend(hit);
            }
        }
        let mut outputs = Vec::new();
        if steps
            .iter()
            .any(|step| step.get("name") == Some(&json!("success")))
        {
            outputs.push(json!({"name": "success", "type": "boolean"}));
        }
        procedures.push(construct(
            id,
            action.get("label").and_then(Value::as_str).unwrap_or(id),
            steps,
            vec![],
            outputs,
            pay,
        ));
    }
    let struggle = spec
        .get("card_struggle")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let cards: Vec<Value> = struggle
        .get("cards")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|row| row.get("id").is_some())
        .cloned()
        .collect();
    let opposition: Vec<Value> = struggle
        .get("opposition_hand")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|cid| {
            cards
                .iter()
                .find(|card| card.get("id") == Some(cid))
                .cloned()
        })
        .collect();
    for card in &cards {
        for play in card
            .get("plays")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(play_id) = play.get("id").and_then(Value::as_str) else {
                continue;
            };
            let icon = play.get("icon").and_then(Value::as_str).unwrap_or("");
            let strength = card
                .pointer(&format!("/icons/{icon}"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let opposing: i64 = opposition
                .iter()
                .map(|row| {
                    row.pointer(&format!("/icons/{icon}"))
                        .and_then(Value::as_i64)
                        .unwrap_or(0)
                })
                .sum();
            let pay = first_cost(play.get("cost"));
            let steps = vec![
                json!({"op": "set", "name": "margin", "type": "number", "value": {"calc": "sub", "of": [{"lit": strength}, {"lit": opposing}]}}),
                json!({"op": "set", "name": "success", "type": "boolean", "value": {"calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}]}}),
                json!({
                    "op": "branch",
                    "when": {"ref": "success"},
                    "then": effect_steps(play.get("win").unwrap_or(&json!({}))),
                    "else": [{
                        "op": "branch",
                        "when": {"calc": "eq", "of": [{"ref": "margin"}, {"lit": 0}]},
                        "then": effect_steps(play.get("tie").unwrap_or(&json!({}))),
                        "else": effect_steps(play.get("loss").unwrap_or(&json!({}))),
                    }],
                }),
            ];
            procedures.push(construct(
                &format!("play_{play_id}"),
                play.get("label").and_then(Value::as_str).unwrap_or(play_id),
                steps,
                vec![],
                vec![
                    json!({"name": "success", "type": "boolean"}),
                    json!({"name": "margin", "type": "number"}),
                ],
                pay,
            ));
        }
    }
    procedures
}

fn storyteller_document(spec: &Value) -> Value {
    let family = catalogues::procedure_family_name(ProcedureFamily::Storyteller);
    let again = spec.get("again");
    let again_lit = match again {
        None | Some(Value::Null) | Some(Value::Bool(false)) => 0,
        Some(Value::String(text)) if text.is_empty() => 0,
        Some(Value::Number(number)) if number.as_i64() == Some(0) => 0,
        Some(value) => value.as_i64().unwrap_or(0),
    };
    let difficulty = spec
        .get("difficulty")
        .and_then(Value::as_i64)
        .filter(|n| *n != 0)
        .unwrap_or(6);
    let ones = match spec.get("ones_cancel") {
        Some(value) => truthy(value),
        None => again_lit == 0,
    };
    let botch = match spec.get("botch") {
        Some(value) => truthy(value),
        None => ones && again_lit == 0,
    };
    let marginal = spec
        .get("marginal_at")
        .and_then(Value::as_i64)
        .filter(|n| *n != 0)
        .unwrap_or(1);
    let complete = spec
        .get("complete_at")
        .and_then(Value::as_i64)
        .filter(|n| *n != 0)
        .unwrap_or(3);
    let exceptional = spec
        .get("exceptional_at")
        .and_then(Value::as_i64)
        .filter(|n| *n != 0)
        .unwrap_or(5);
    let roll_step = json!({
        "op": "roll", "as": "check", "count": {"ref": "input.pool"}, "sides": 10,
        "instrument": family, "mode": "successes",
        "difficulty": {"ref": "input.difficulty"}, "again": again_lit,
        "cancel_ones": ones, "botch": botch,
        "marginal_at": marginal, "complete_at": complete, "exceptional_at": exceptional,
        "extra": {"ref": "input.willpower"},
    });
    let check = construct(
        "check",
        "Attribute + Ability",
        vec![
            roll_step.clone(),
            json!({"op": "set", "name": "successes", "type": "number", "value": {"read": "check", "reading": "successes"}}),
            json!({"op": "set", "name": "success", "type": "boolean", "value": {"calc": "gt", "of": [{"read": "check", "reading": "successes"}, {"lit": 0}]}}),
            json!({"op": "set", "name": "botch", "type": "boolean", "value": {"calc": "eq", "of": [{"read": "check", "reading": "margin"}, {"lit": -1}]}}),
        ],
        inputs_n(&["pool", "difficulty", "willpower"]),
        vec![
            json!({"name": "successes", "type": "number"}),
            json!({"name": "success", "type": "boolean"}),
            json!({"name": "botch", "type": "boolean"}),
        ],
        None,
    );
    let mut attack_roll = roll_step.clone();
    attack_roll["as"] = json!("attack");
    attack_roll["count"] = json!({"ref": "input.attack_pool"});
    attack_roll.as_object_mut().unwrap().remove("extra");
    let mut soak_roll = roll_step;
    soak_roll["as"] = json!("soak");
    soak_roll["count"] = json!({"ref": "input.soak_pool"});
    soak_roll["marginal_at"] = json!(1);
    soak_roll.as_object_mut().unwrap().remove("extra");
    let attack = construct(
        "attack",
        "Blow",
        vec![
            attack_roll,
            soak_roll,
            json!({"op": "set", "name": "damage", "type": "number", "value": {"calc": "max", "of": [
                {"calc": "sub", "of": [
                    {"read": "attack", "reading": "successes"},
                    {"read": "soak", "reading": "successes"},
                ]},
                {"lit": 0},
            ]}}),
            json!({"op": "set", "name": "hit", "type": "boolean", "value": {"calc": "gt", "of": [{"ref": "damage"}, {"lit": 0}]}}),
        ],
        inputs_n(&["attack_pool", "soak_pool", "difficulty"]),
        vec![
            json!({"name": "damage", "type": "number"}),
            json!({"name": "hit", "type": "boolean"}),
        ],
        None,
    );
    let humanity = construct(
        "humanity",
        "Humanity",
        vec![
            json!({"op": "set", "name": "humanity", "type": "number", "value": {"calc": "add", "of": [{"ref": "input.conscience"}, {"ref": "input.self_control"}]}}),
        ],
        inputs_n(&["conscience", "self_control"]),
        vec![json!({"name": "humanity", "type": "number"})],
        None,
    );
    let willpower = construct(
        "willpower",
        "Willpower",
        vec![
            json!({"op": "set", "name": "willpower", "type": "number", "value": {"ref": "input.courage"}}),
        ],
        inputs_n(&["courage"]),
        vec![json!({"name": "willpower", "type": "number"})],
        None,
    );
    let mut sheet = Map::new();
    for key in [
        "attributes",
        "abilities",
        "backgrounds",
        "disciplines",
        "humanity_from",
        "willpower_from",
    ] {
        if let Some(rows) = spec.get(key).and_then(Value::as_array) {
            sheet.insert(key.into(), json!(rows));
        }
    }
    let initiative = family_roll(
        "initiative",
        "Initiative",
        family,
        "initiative",
        json!(1),
        10,
        inputs_n(&["bonus"]),
        json!({"bonus": {"ref": "input.bonus"}}),
    );
    let health = family_roll(
        "health",
        "Health levels",
        family,
        "health",
        json!(0),
        10,
        inputs_n(&["marked"]),
        json!({"marked": {"ref": "input.marked"}}),
    );
    let pool = family_roll(
        "pool",
        "Dice pool",
        family,
        "pool",
        json!(0),
        10,
        inputs_n(&["attribute", "ability"]),
        json!({"attribute": {"ref": "input.attribute"}, "ability": {"ref": "input.ability"}}),
    );
    let mut willpower_spend = family_roll(
        "willpower_spend",
        "Spend Willpower",
        family,
        "willpower_spend",
        json!(0),
        10,
        inputs_n(&["successes"]),
        json!({"successes": {"ref": "input.successes"}, "spent": {"lit": 1}}),
    );
    willpower_spend.as_object_mut().unwrap().insert(
        "cost".into(),
        json!([{"resource": "willpower", "amount": 1}]),
    );
    let soak = construct(
        "soak",
        "Soak",
        vec![
            json!({
                "op": "roll", "as": "die", "count": {"ref": "input.pool"}, "sides": 10, "mode": "sum",
                "instrument": "family", "family": family, "call": "soak",
                "with": {"difficulty": {"lit": difficulty}},
            }),
            json!({"op": "set", "name": "success", "type": "boolean", "value": {"calc": "gt", "of": [{"read": "die", "reading": "hit"}, {"lit": 0}]}}),
            json!({"op": "set", "name": "total", "type": "number", "value": {"read": "die", "reading": "successes"}}),
            json!({"op": "set", "name": "margin", "type": "number", "value": {"read": "die", "reading": "margin"}}),
        ],
        inputs_n(&["pool"]),
        outputs_std(),
        None,
    );
    document(
        vec![
            check,
            attack,
            humanity,
            willpower,
            initiative,
            health,
            soak,
            pool,
            willpower_spend,
        ],
        "storyteller-procedures-1",
        Some(vec![resource("willpower", "Willpower", 0, 10, 1)]),
        Some(vec![track("humanity", "Humanity", 0, 10, 7)]),
        if sheet.is_empty() {
            None
        } else {
            Some(Value::Object(sheet))
        },
        Some(
            json!({"enemy": ["hp", "pool", "soak"], "check": ["attribute", "ability"], "situation": ["health"]}),
        ),
        Some(
            json!([{"id": "humanity_low", "for": "dialogue", "when": {"track": "humanity", "below": 3}}]),
        ),
    )
}

#[allow(clippy::too_many_arguments)]
fn family_roll(
    id: &str,
    label: &str,
    family: &str,
    call: &str,
    count: Value,
    sides: i64,
    inputs: Vec<Value>,
    passed: Value,
) -> Value {
    construct(
        id,
        label,
        vec![
            json!({
                "op": "roll", "as": "die", "count": count_value(&count), "sides": sides, "mode": "sum",
                "instrument": "family", "family": family, "call": call, "with": passed,
            }),
            json!({"op": "set", "name": "success", "type": "boolean", "value": {"calc": "gt", "of": [{"read": "die", "reading": "hit"}, {"lit": 0}]}}),
            json!({"op": "set", "name": "total", "type": "number", "value": {"read": "die", "reading": "successes"}}),
            json!({"op": "set", "name": "margin", "type": "number", "value": {"read": "die", "reading": "margin"}}),
        ],
        inputs,
        outputs_std(),
        None,
    )
}

fn attach(mut document: Value, profile: &Value) -> Value {
    let family = catalogues::procedure_family(profile);
    publish_numbers(&mut document, profile);
    if family == ProcedureFamily::Dice {
        ensure_rows(
            &mut document,
            "resources",
            &[
                resource("hp", "Health", 0, 99, 10),
                resource("light", "Light", 0, 6, 0),
            ],
        );
        ensure_rows(
            &mut document,
            "tracks",
            &[
                track("round", "Round", 0, 999, 0),
                track("clock", "Clock", 0, 12, 0),
            ],
        );
        publish_ruledata(&mut document, profile);
        let compiled = dice_procedures(profile, &document);
        let mut procedures = compiled;
        if let Some(rows) = document.get("procedures").and_then(Value::as_array) {
            procedures.extend(rows.iter().cloned());
        }
        document
            .as_object_mut()
            .unwrap()
            .insert("procedures".into(), json!(procedures));
    } else {
        let extra = module_procedures(family, &document);
        if !extra.is_empty() {
            let mut procedures = document
                .get("procedures")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            procedures.extend(extra);
            document
                .as_object_mut()
                .unwrap()
                .insert("procedures".into(), json!(procedures));
        }
    }
    document
}

fn annotate(document: Option<Value>, family: ProcedureFamily) -> Option<Value> {
    let mut document = document?;
    let family_name = catalogues::procedure_family_name(family);
    if let Some(rows) = document.get_mut("procedures").and_then(Value::as_array_mut) {
        for proc in rows {
            if !proc.is_object() {
                continue;
            }
            let group = proc
                .get("group")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if group.is_empty() {
                let found = group_of(proc, family_name);
                proc.as_object_mut()
                    .unwrap()
                    .insert("group".into(), json!(found));
            }
            if family == ProcedureFamily::Dice {
                let when = proc
                    .get("when")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if when.is_empty() {
                    if let Some(line) =
                        dice_when(proc.get("id").and_then(Value::as_str).unwrap_or(""))
                    {
                        proc.as_object_mut()
                            .unwrap()
                            .insert("when".into(), json!(line));
                    }
                }
            }
        }
    }
    Some(document)
}

pub fn group_of(proc: &Value, family: &str) -> String {
    let id = proc.get("id").and_then(Value::as_str).unwrap_or("");
    if family == catalogues::procedure_family_name(ProcedureFamily::Dice) {
        if let Some(group) = dice_group(id) {
            return group.into();
        }
    }
    if family == catalogues::procedure_family_name(ProcedureFamily::Quorum) {
        return "Moves and proposals".into();
    }
    let ident = id.to_lowercase();
    for (name, words) in GROUPS {
        if words.iter().any(|word| ident.contains(word)) {
            return (*name).into();
        }
    }
    let ops: HashSet<String> = proc
        .get("steps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|step| step.get("op").and_then(Value::as_str).map(str::to_string))
        .collect();
    if ops.contains("roll") {
        "Rolls and checks".into()
    } else {
        "Other rules".into()
    }
}

const GROUPS: &[(&str, &[&str])] = &[
    (
        "Advancement",
        &[
            "xp",
            "improve",
            "skill_gain",
            "skill_tick",
            "proficiency",
            "half_level",
            "ability_mod",
            "stuff",
        ],
    ),
    (
        "Combat",
        &[
            "attack",
            "strike",
            "blow",
            "boss",
            "counter",
            "defence",
            "defense",
            "evade",
            "opportunity",
            "damage",
            "shock",
            "killing",
            "soak",
            "absorb",
            "location",
        ],
    ),
    (
        "Harm and recovery",
        &[
            "harm",
            "health",
            "hit_points",
            "wear",
            "dying",
            "death",
            "bloodied",
            "surge",
            "fatigue",
            "stability",
            "stress",
            "consequence",
            "concede",
            "taken_out",
            "endurance",
            "cure",
            "wound",
        ],
    ),
    (
        "Mind and omens",
        &[
            "sanity",
            "insanity",
            "humanity",
            "willpower",
            "morale",
            "toll",
            "omen",
            "trespasser",
            "bargain",
            "concentration",
        ],
    ),
    (
        "Time and turns",
        &[
            "turn",
            "initiative",
            "clock",
            "timer",
            "tick",
            "torch",
            "wandering",
            "exploration",
            "round",
            "distance",
            "heat",
            "chance",
        ],
    ),
    (
        "Rolls and checks",
        &[
            "check",
            "test",
            "roll",
            "save",
            "success",
            "contest",
            "opposed",
            "compare",
            "action",
            "fortune",
            "gate",
            "attempt",
            "effort",
            "resolve",
            "advantage",
            "disadvantage",
            "bonus_die",
            "penalty_die",
            "push",
            "assist",
            "invoke",
            "reroll",
            "take10",
            "take20",
            "confirm",
            "focus",
            "reaction",
            "thief",
            "clue",
            "skill",
            "footing",
            "draw_steel",
            "challenge",
            "spend",
        ],
    ),
];

fn dice_group(id: &str) -> Option<&'static str> {
    Some(match id {
        "open_pool" | "check" | "gate" => "Rounds and resolution",
        "attack" | "boss_attack" | "counter" => "Combat",
        "sanity_toll" => "Vitals and omens",
        _ => return None,
    })
}

fn dice_when(id: &str) -> Option<&'static str> {
    Some(match id {
        "open_pool" => "The player requests a fresh pool of bound dice.",
        "check" => "A play calls for a plain check against a difficulty.",
        "gate" => "A play is gated by the room, the target and what the player commits.",
        "attack" => "An actor chooses a direct attack.",
        "boss_attack" => "A boss rolls a pair of dice against armour.",
        "sanity_toll" => "A place or a creature takes a toll on the mind.",
        "counter" => "A blow is pending and the player chooses a response.",
        _ => return None,
    })
}

fn dice_procedures(profile: &Value, doc: &Value) -> Vec<Value> {
    let raw = mechanic_map();
    let have: HashSet<String> = doc
        .get("procedures")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    let mut have = have;
    let numbers = number_map(doc);
    let family = catalogues::procedure_family_name(ProcedureFamily::Dice);
    let mut built = Vec::new();
    if let Some(map) = raw.as_object() {
        for item in map.values() {
            if let Some(procedure) = dice_one(item, &numbers, &have, family) {
                have.insert(
                    procedure
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                );
                built.push(procedure);
            }
        }
    }
    let _ = profile;
    built
}

fn dice_one(
    item: &Value,
    numbers: &HashMap<String, i64>,
    have: &HashSet<String>,
    family: &str,
) -> Option<Value> {
    let raw_id = item.get("id").and_then(Value::as_str)?;
    let pid = if raw_id == "check" {
        "situational"
    } else {
        raw_id
    };
    if have.contains(pid) {
        return None;
    }
    let call = match raw_id {
        "plain" => "check",
        "check" => "gate",
        "boss" => "boss",
        other => other,
    };
    let mut params = Map::new();
    let mut rule_names: Vec<String> = item
        .get("rules")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|key| key.as_str().map(str::to_string))
        .collect();
    if matches!(raw_id, "boss" | "settle" | "direct") {
        for key in ["crit_natural", "fumble_natural", "crit_multiplier"] {
            if !rule_names.iter().any(|name| name == key) {
                rule_names.push(key.into());
            }
        }
    }
    for key in &rule_names {
        if numbers.contains_key(key) {
            params.insert(key.clone(), json!({"ref": format!("value.{key}")}));
        }
    }
    params.insert("ruledata".into(), json!({"ref": "value.ruledata"}));
    let mut inputs = Vec::new();
    for name in dice_inputs(raw_id) {
        inputs.push(json!({"name": name, "type": "number"}));
        params.insert((*name).into(), json!("in"));
    }
    for (key, resource) in dice_resource(raw_id) {
        params.insert(
            (*key).into(),
            json!({"ref": format!("resource.{resource}")}),
        );
    }
    let (count, sides) = if raw_id == "pool" {
        let count = if numbers.contains_key("die_count") {
            json!({"ref": "value.die_count"})
        } else {
            json!(4)
        };
        (count, numbers.get("die_sides").copied().unwrap_or(4).max(1))
    } else if raw_id == "boss" {
        (json!(2), 20)
    } else if dice_roll_one(raw_id) {
        (json!(1), 20)
    } else {
        (json!(0), 20)
    };
    let mut procedure = proc_call(
        pid,
        item.get("title").and_then(Value::as_str).unwrap_or(pid),
        family,
        call,
        count,
        sides,
        inputs,
        Value::Object(params),
        None,
        None,
    );
    let (before, after) = dice_extras(raw_id, numbers);
    if let Some(steps) = procedure.get_mut("steps").and_then(Value::as_array_mut) {
        let mut next = before;
        next.extend(steps.clone());
        next.extend(after);
        *steps = next;
    }
    if raw_id == "boss" {
        push_step(
            &mut procedure,
            json!({"op": "set", "name": "table", "type": "number", "value": {"read": "die", "reading": "sum"}}),
        );
        push_output(&mut procedure, json!({"name": "table", "type": "number"}));
    }
    let map = procedure.as_object_mut().unwrap();
    map.insert(
        "group".into(),
        json!(item.get("group").and_then(Value::as_str).unwrap_or("")),
    );
    map.insert(
        "when".into(),
        json!(item.get("when").and_then(Value::as_str).unwrap_or("")),
    );
    map.insert("player_action".into(), json!(true));
    let mut sources = Vec::new();
    for source in item
        .get("sources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if source.get("symbol").and_then(Value::as_str).is_some() {
            sources.push(locate(source));
        }
    }
    if !sources.is_empty() {
        map.insert("sources".into(), json!(sources));
    }
    Some(procedure)
}

fn dice_inputs(id: &str) -> &'static [&'static str] {
    match id {
        "vitals" => &["hp", "sanity_spent"],
        "improve" => &["gain"],
        "spend" => &["cost"],
        "hurt" => &["amount"],
        "cure" => &["cost"],
        "take" => &["held"],
        "plain" => &["modifier", "dc"],
        "check" => &["dc", "proficiency"],
        "direct" | "stage" | "settle" | "opening" => &["ac"],
        "boss" => &["to_hit", "ac"],
        "look" | "lock" | "use" => &["modifier", "dc"],
        "react" => &["dc", "proficiency"],
        _ => &[],
    }
}

fn dice_resource(id: &str) -> &'static [(&'static str, &'static str)] {
    match id {
        "spend" => &[("brawn", "brawn")],
        "hurt" => &[("hp", "hp")],
        "cure" => &[("sanity", "sanity")],
        _ => &[],
    }
}

fn dice_roll_one(id: &str) -> bool {
    matches!(
        id,
        "plain"
            | "check"
            | "stage"
            | "react"
            | "settle"
            | "direct"
            | "look"
            | "omen"
            | "opening"
            | "use"
            | "lock"
            | "improvise"
    )
}

fn dice_extras(raw_id: &str, numbers: &HashMap<String, i64>) -> (Vec<Value>, Vec<Value>) {
    let mut before = Vec::new();
    let mut after = Vec::new();
    if matches!(raw_id, "time" | "session" | "clear") {
        before.push(json!({"op": "advance", "track": "round", "amount": 1}));
    }
    if matches!(raw_id, "clock" | "schedule" | "dock") {
        before.push(json!({"op": "advance", "track": "clock", "amount": 1}));
    }
    if raw_id == "look" {
        before.push(json!({"op": "adjust", "resource": "vision", "amount": {"lit": -1}}));
    }
    if raw_id == "session" {
        before.push(json!({"op": "emit", "event": "turn", "for": "scenario"}));
    }
    let emit = match raw_id {
        "take" => Some("take"),
        "transfer" => Some("transfer"),
        "clear" => Some("clear"),
        "spawn" => Some("spawn"),
        "move" => Some("move"),
        "variant" => Some("variant"),
        "dock" => Some("dock"),
        "captain" => Some("captain"),
        "chamber" => Some("chamber"),
        "beat" => Some("beat"),
        "opening" => Some("enemy_turn"),
        _ => None,
    };
    if let Some(event) = emit {
        after.push(json!({"op": "emit", "event": event, "for": "scenario"}));
    }
    let unlock = match raw_id {
        "examine" | "study" | "read" | "talk" | "memory" | "facts" | "journal" | "codex"
        | "bargain" => Some(raw_id),
        _ => None,
    };
    if let Some(ability) = unlock {
        after.push(json!({"op": "unlock", "ability": ability}));
    }
    if matches!(raw_id, "take" | "transfer" | "glance") {
        after.push(json!({"op": "target", "who": "self", "as": "chosen"}));
    }
    if raw_id == "spend" {
        after.push(json!({"op": "adjust", "resource": "brawn", "amount": {"calc": "sub", "of": [{"lit": 0}, {"ref": "input.cost"}]}}));
        after.push(json!({"op": "commit"}));
    }
    if raw_id == "react" {
        after.push(json!({"op": "adjust", "resource": "reaction", "amount": {"lit": -1}}));
    }
    if raw_id == "hurt" {
        after.push(json!({"op": "adjust", "resource": "hp", "amount": {"calc": "sub", "of": [{"lit": 0}, {"ref": "input.amount"}]}}));
    }
    if raw_id == "cure" {
        after.push(json!({"op": "adjust", "resource": "sanity", "amount": {"calc": "sub", "of": [{"lit": 0}, {"ref": "input.cost"}]}}));
    }
    if matches!(raw_id, "settle" | "direct") {
        after.push(json!({"op": "adjust", "resource": "hp", "amount": {"calc": "sub", "of": [{"lit": 0}, {"ref": "margin"}]}}));
    }
    if raw_id == "mind" && numbers.contains_key("lit_entry_heal") {
        after.push(json!({"op": "adjust", "resource": "sanity", "amount": {"ref": "value.lit_entry_heal"}}));
    }
    if raw_id == "flame" {
        after.push(json!({"op": "adjust", "resource": "light", "amount": {"lit": 1}}));
    }
    if raw_id == "effect" {
        after.push(
            json!({"op": "effect", "id": "chosen", "listen": "adjust", "resource": "hp", "add": 0}),
        );
    }
    if matches!(
        raw_id,
        "condition" | "status" | "crack" | "curse" | "marks" | "chamber"
    ) && numbers.contains_key("conditions")
    {
        after.push(json!({"op": "branch", "when": {"ref": "value.conditions"}, "then": [{"op": "condition", "id": raw_id}]}));
    } else if matches!(raw_id, "crack" | "curse" | "marks" | "chamber") {
        after.push(json!({"op": "condition", "id": raw_id}));
    }
    if matches!(raw_id, "end" | "ending") {
        after.push(
            json!({"op": "end", "outcome": if raw_id == "end" { "ended" } else { "victory" }}),
        );
    }
    (before, after)
}

fn module_procedures(family: ProcedureFamily, doc: &Value) -> Vec<Value> {
    let Some(path) = catalogues::procedure_engine_file(family) else {
        return vec![];
    };
    let functions = engine_functions(path);
    let have: HashSet<String> = doc
        .get("procedures")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    let numbers = number_map(doc);
    let family_name = catalogues::procedure_family_name(family);
    let mut rows = Vec::new();
    for function in functions {
        if have.contains(&function.name) {
            continue;
        }
        rows.push(function_procedure(family_name, &function, &numbers));
    }
    rows.sort_by(|left, right| {
        left.get("group")
            .and_then(Value::as_str)
            .unwrap_or("")
            .cmp(right.get("group").and_then(Value::as_str).unwrap_or(""))
            .then_with(|| {
                left.get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .cmp(right.get("label").and_then(Value::as_str).unwrap_or(""))
            })
    });
    rows
}

fn function_procedure(family: &str, function: &EngineFn, numbers: &HashMap<String, i64>) -> Value {
    let mut inputs = Vec::new();
    let mut params = Map::new();
    let mut dice = false;
    for param in &function.params {
        if param.dice {
            dice = true;
            continue;
        }
        if param.filled {
            continue;
        }
        if param.has_default && !numbers.contains_key(&param.name) {
            continue;
        }
        if numbers.contains_key(&param.name) {
            params.insert(
                param.name.clone(),
                json!({"ref": format!("value.{}", param.name)}),
            );
            continue;
        }
        if !param.has_default {
            let kind = if param.annotation.contains("str") {
                "entity"
            } else {
                "number"
            };
            inputs.push(json!({"name": param.name, "type": kind}));
            params.insert(param.name.clone(), json!("in"));
        }
    }
    let mut procedure = proc_call(
        &function.name,
        &title_case(&function.name),
        family,
        &function.name,
        json!(if dice { 4 } else { 0 }),
        if dice { 6 } else { 20 },
        inputs,
        Value::Object(params),
        None,
        None,
    );
    let map = procedure.as_object_mut().unwrap();
    map.insert(
        "group".into(),
        json!(group_of(&json!({"id": function.name}), family)),
    );
    map.insert(
        "when".into(),
        json!(function
            .doc
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches('.')),
    );
    map.insert("player_action".into(), json!(true));
    procedure
}

fn dice_catalogue(runnable: &HashMap<String, String>) -> Vec<Value> {
    let raw = mechanic_map();
    let mut rows = Vec::new();
    if let Some(map) = raw.as_object() {
        for item in map.values() {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            let built = reference_from_map(item);
            let label = built.get("label").and_then(Value::as_str).unwrap_or("");
            if runnable.contains_key(id) || runnable.values().any(|value| value == label) {
                continue;
            }
            rows.push(built);
        }
    }
    rows
}

fn module_catalogue(family: ProcedureFamily, runnable: &HashMap<String, String>) -> Vec<Value> {
    let Some(path) = catalogues::procedure_engine_file(family) else {
        return vec![];
    };
    let family_name = catalogues::procedure_family_name(family);
    let mut rows = Vec::new();
    for function in engine_functions(path) {
        if runnable.contains_key(&function.name) {
            continue;
        }
        let paragraphs: Vec<String> = function
            .doc
            .split("\n\n")
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(str::to_string)
            .collect();
        let paragraphs = if paragraphs.is_empty() {
            vec![format!("Implemented by {}.", function.name)]
        } else {
            paragraphs
        };
        rows.push(json!({
            "id": function.name,
            "label": title_case(&function.name).trim_end_matches('.'),
            "group": group_of(&json!({"id": function.name}), family_name),
            "when": function.doc.lines().next().unwrap_or("").trim().trim_end_matches('.'),
            "reference": true,
            "player_action": false,
            "steps": paragraphs.iter().map(|part| json!({"op": "note", "text": part})).collect::<Vec<_>>(),
            "sources": [{"file": path, "symbol": function.name, "line": function.line, "end": function.line}],
            "native_boundary": "",
        }));
    }
    rows.sort_by(|left, right| {
        left.get("group")
            .and_then(Value::as_str)
            .unwrap_or("")
            .cmp(right.get("group").and_then(Value::as_str).unwrap_or(""))
            .then_with(|| {
                left.get("label")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .cmp(right.get("label").and_then(Value::as_str).unwrap_or(""))
            })
    });
    rows
}

fn reference_from_map(item: &Value) -> Value {
    let mut steps = Vec::new();
    for line in item
        .get("steps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let text = line.as_str().unwrap_or("").trim();
        if !text.is_empty() {
            steps.push(json!({"op": "note", "text": text}));
        }
    }
    let mut sources = Vec::new();
    for source in item
        .get("sources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if source.get("symbol").and_then(Value::as_str).is_some() {
            sources.push(locate(source));
        }
    }
    json!({
        "id": item.get("id").and_then(Value::as_str).unwrap_or(""),
        "label": item.get("title").and_then(Value::as_str).or_else(|| item.get("id").and_then(Value::as_str)).unwrap_or(""),
        "group": item.get("group").and_then(Value::as_str).unwrap_or(""),
        "when": item.get("when").and_then(Value::as_str).unwrap_or(""),
        "reference": true,
        "player_action": false,
        "steps": steps,
        "sources": sources,
        "native_boundary": item.get("native_boundary").and_then(Value::as_str).unwrap_or(""),
    })
}

fn locate(source: &Value) -> Value {
    let mut recorded = source.clone();
    let file = recorded
        .get("file")
        .and_then(Value::as_str)
        .unwrap_or("")
        .replace("prototype/dmcore/", "engine/dmcore/");
    recorded
        .as_object_mut()
        .unwrap()
        .insert("file".into(), json!(file.clone()));
    let symbol = recorded
        .get("symbol")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let Some(start) = def_line(&repo_root().join(&file), &symbol) else {
        return recorded;
    };
    let recorded_line = recorded
        .get("line")
        .and_then(Value::as_i64)
        .unwrap_or(start);
    let recorded_end = recorded.get("end").and_then(Value::as_i64).unwrap_or(start);
    let span = (recorded_end - recorded_line).max(0);
    let map = recorded.as_object_mut().unwrap();
    map.insert("line".into(), json!(start));
    map.insert("end".into(), json!(start + span));
    recorded
}

fn def_line(path: &Path, symbol: &str) -> Option<i64> {
    let text = fs::read_to_string(path).ok()?;
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        let rest = trimmed
            .strip_prefix("async def ")
            .or_else(|| trimmed.strip_prefix("def "));
        if let Some(rest) = rest {
            let name = rest.split('(').next().unwrap_or("").trim();
            if name == symbol {
                return Some((index + 1) as i64);
            }
        }
    }
    None
}

struct EngineFn {
    name: String,
    params: Vec<EngineParam>,
    doc: String,
    line: i64,
}

struct EngineParam {
    name: String,
    annotation: String,
    has_default: bool,
    dice: bool,
    filled: bool,
}

fn engine_functions(relative: &str) -> Vec<EngineFn> {
    let path = repo_root().join(relative);
    let Ok(text) = fs::read_to_string(&path) else {
        return vec![];
    };
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        if !(line.starts_with("def ") || line.starts_with("async def ")) {
            index += 1;
            continue;
        }
        let start = index;
        let mut signature = line.to_string();
        while !signature_complete(&signature) && index + 1 < lines.len() {
            index += 1;
            signature.push('\n');
            signature.push_str(lines[index]);
        }
        let name = signature
            .trim_start_matches("async ")
            .trim_start_matches("def ")
            .split('(')
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        if name.starts_with('_') {
            index += 1;
            continue;
        }
        let params = parse_params(&signature);
        let mut doc = String::new();
        let mut look = index + 1;
        while look < lines.len() && lines[look].trim().is_empty() {
            look += 1;
        }
        if look < lines.len() {
            let trimmed = lines[look].trim();
            if let Some(quote) = trimmed
                .strip_prefix("\"\"\"")
                .or_else(|| trimmed.strip_prefix("'''"))
            {
                let mark = if trimmed.starts_with("\"\"\"") {
                    "\"\"\""
                } else {
                    "'''"
                };
                if let Some(end) = quote.find(mark) {
                    doc = quote[..end].to_string();
                } else {
                    let mut parts = vec![quote.to_string()];
                    look += 1;
                    while look < lines.len() {
                        if let Some(end) = lines[look].find(mark) {
                            parts.push(lines[look][..end].to_string());
                            break;
                        }
                        parts.push(lines[look].to_string());
                        look += 1;
                    }
                    doc = parts.join("\n");
                }
            }
        }
        out.push(EngineFn {
            name,
            params,
            doc,
            line: (start + 1) as i64,
        });
        index += 1;
    }
    out
}

fn signature_complete(signature: &str) -> bool {
    let mut depth = 0;
    for ch in signature.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ':' if depth == 0 => return true,
            _ => {}
        }
    }
    false
}

fn parse_params(signature: &str) -> Vec<EngineParam> {
    let Some(start) = signature.find('(') else {
        return vec![];
    };
    let Some(end) = signature.rfind(')') else {
        return vec![];
    };
    let body = &signature[start + 1..end];
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0;
    for ch in body.chars() {
        match ch {
            '(' | '[' | '{' => {
                depth += 1;
                current.push(ch);
            }
            ')' | ']' | '}' => {
                depth -= 1;
                current.push(ch);
            }
            ',' if depth == 0 => {
                parts.push(current.trim().to_string());
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_string());
    }
    let mut out = Vec::new();
    for part in parts {
        if part == "*" || part == "/" || part.starts_with('*') {
            continue;
        }
        let (left, default) = match part.split_once('=') {
            Some((left, _)) => (left.trim(), true),
            None => (part.as_str(), false),
        };
        let (name, annotation) = match left.split_once(':') {
            Some((name, annotation)) => (name.trim().to_string(), annotation.trim().to_string()),
            None => (left.trim().to_string(), String::new()),
        };
        if name.is_empty() {
            continue;
        }
        let dice = is_dice(&name, &annotation);
        let filled = filled_by_invoker(&name, &annotation, dice);
        out.push(EngineParam {
            name,
            annotation,
            has_default: default,
            dice,
            filled,
        });
    }
    out
}

fn is_dice(name: &str, annotation: &str) -> bool {
    if annotation.contains("tuple") {
        return false;
    }
    name == "dice"
        || name == "faces"
        || annotation.contains("list[int]")
        || annotation.contains("Sequence[int]")
}

fn filled_by_invoker(name: &str, annotation: &str, dice: bool) -> bool {
    if matches!(
        name,
        "ratings" | "entries" | "actors" | "sets" | "frame" | "ledger" | "specs" | "party_ids"
    ) {
        return true;
    }
    if annotation.contains("Outcome") || annotation.contains("dict") {
        return true;
    }
    (annotation.contains("list")
        || annotation.contains("Sequence")
        || annotation.contains("Iterable"))
        && !dice
}

fn mechanic_map() -> Value {
    let path = repo_root().join(catalogues::procedure_dice_map_path());
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}))
}

fn repo_root() -> PathBuf {
    if let Ok(engine) = std::env::var("DM_ENGINE_DIR") {
        let path = PathBuf::from(engine);
        if path.file_name().and_then(|name| name.to_str()) == Some("engine") {
            return path.parent().unwrap_or(&path).to_path_buf();
        }
        if path.join("dmcore").is_dir() {
            return path.parent().unwrap_or(&path).to_path_buf();
        }
        return path;
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn publish_numbers(doc: &mut Value, profile: &Value) {
    let Some(rules) = profile.get("rules").and_then(Value::as_object) else {
        return;
    };
    let mut have: HashSet<String> = doc
        .get("values")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    let mut rows = doc
        .get("values")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for (key, value) in rules {
        if have.contains(key) || !ident(key) {
            continue;
        }
        let number = if let Some(flag) = value.as_bool() {
            if flag {
                1
            } else {
                0
            }
        } else if let Some(number) = value.as_i64() {
            number
        } else {
            continue;
        };
        rows.push(json!({"id": key, "type": "number", "initial": number}));
        have.insert(key.clone());
    }
    if !rows.is_empty() {
        doc.as_object_mut()
            .unwrap()
            .insert("values".into(), json!(rows));
    }
}

fn publish_ruledata(doc: &mut Value, profile: &Value) {
    let Some(rules) = profile.get("rules").and_then(Value::as_object) else {
        return;
    };
    let mut blob = Map::new();
    for (key, value) in rules {
        if value.is_object() || value.is_array() {
            blob.insert(key.clone(), value.clone());
        }
    }
    if blob.is_empty() {
        return;
    }
    let mut rows = doc
        .get("values")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if rows
        .iter()
        .any(|row| row.get("id").and_then(Value::as_str) == Some("ruledata"))
    {
        return;
    }
    rows.push(json!({
        "id": "ruledata",
        "type": "dice",
        "initial": python_stored_json(&Value::Object(blob)),
    }));
    doc.as_object_mut()
        .unwrap()
        .insert("values".into(), json!(rows));
}

fn ensure_rows(doc: &mut Value, key: &str, rows: &[Value]) {
    let mut have: HashSet<String> = doc
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    let mut body = doc
        .get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for row in rows {
        let id = row.get("id").and_then(Value::as_str).unwrap_or("");
        if !have.contains(id) {
            body.push(row.clone());
            have.insert(id.to_string());
        }
    }
    doc.as_object_mut().unwrap().insert(key.into(), json!(body));
}

fn number_map(doc: &Value) -> HashMap<String, i64> {
    let mut found = HashMap::new();
    for row in doc
        .get("values")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if row.get("type").and_then(Value::as_str) != Some("number") {
            continue;
        }
        let Some(id) = row.get("id").and_then(Value::as_str) else {
            continue;
        };
        if let Some(initial) = row.get("initial").and_then(Value::as_i64) {
            found.insert(id.to_string(), initial);
        }
    }
    found
}

fn runnable_ids(profile: &Value) -> HashMap<String, String> {
    let mut found = HashMap::new();
    for row in profile
        .pointer("/procedures/procedures")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(id) = row.get("id").and_then(Value::as_str) {
            found.insert(
                id.to_string(),
                row.get("label")
                    .and_then(Value::as_str)
                    .unwrap_or(id)
                    .to_string(),
            );
        }
    }
    found
}

fn default_protocol() -> Value {
    json!({
        "id": catalogues::procedure_family_name(ProcedureFamily::Quorum),
        "moves": [
            {"id": "cite", "cost": {"Attention": 0}},
            {"id": "challenge", "cost": {"Attention": 1}, "discounts": {"critic": 1}},
            {"id": "revise", "cost": {"Attention": 0}},
            {"id": "propose", "cost": {"Attention": 1}, "discounts": {"composer": 1}},
            {"id": "retrieve", "cost": {"Attention": 1}},
            {"id": "seal", "cost": {"Attention": 0}},
            {"id": "pass", "cost": {"Attention": 0}},
        ],
        "win": {"min_seals": "all", "max_open_challenges": null},
        "lose": {"ticks_lte": 0, "drift_gte": 3},
    })
}

fn construct(
    id: &str,
    label: &str,
    steps: Vec<Value>,
    inputs: Vec<Value>,
    outputs: Vec<Value>,
    cost: Option<Value>,
) -> Value {
    let mut proc = json!({
        "id": id,
        "label": label,
        "actor": "self",
        "steps": steps,
        "inputs": inputs,
        "outputs": outputs,
    });
    if let Some(cost) = cost {
        proc.as_object_mut().unwrap().insert("cost".into(), cost);
    }
    proc
}

#[allow(clippy::too_many_arguments)]
fn proc_call(
    id: &str,
    label: &str,
    family: &str,
    call: &str,
    count: Value,
    sides: i64,
    inputs: Vec<Value>,
    params: Value,
    keep: Option<&str>,
    cost: Option<Value>,
) -> Value {
    let mut passed = Map::new();
    if let Some(map) = params.as_object() {
        for (key, spec) in map {
            if spec == "in" {
                passed.insert(key.clone(), json!({"ref": format!("input.{key}")}));
            } else {
                passed.insert(key.clone(), value_of(spec));
            }
        }
    }
    let mut step = json!({
        "op": "roll", "as": "die",
        "count": count_value(&count),
        "sides": sides, "mode": "sum",
        "instrument": "family", "family": family, "call": call, "with": passed,
    });
    if let Some(keep) = keep {
        step["keep"] = json!(keep);
        step["keep_n"] = json!(1);
    }
    construct(
        id,
        label,
        vec![
            step,
            json!({"op": "set", "name": "success", "type": "boolean", "value": {"calc": "gt", "of": [{"read": "die", "reading": "hit"}, {"lit": 0}]}}),
            json!({"op": "set", "name": "total", "type": "number", "value": {"read": "die", "reading": "successes"}}),
            json!({"op": "set", "name": "margin", "type": "number", "value": {"read": "die", "reading": "margin"}}),
        ],
        inputs,
        outputs_std(),
        cost,
    )
}

#[allow(clippy::too_many_arguments)]
fn simple(
    family: &str,
    id: &str,
    label: &str,
    call: &str,
    count: i64,
    sides: i64,
    inputs: &[&str],
    params: Value,
) -> Value {
    proc_call(
        id,
        label,
        family,
        call,
        json!(count),
        sides,
        inputs_n(inputs),
        params,
        None,
        None,
    )
}

fn document(
    procedures: Vec<Value>,
    revision: &str,
    resources: Option<Vec<Value>>,
    tracks: Option<Vec<Value>>,
    sheet: Option<Value>,
    presents: Option<Value>,
    events: Option<Value>,
) -> Value {
    let mut doc = json!({"version": 1, "revision": revision, "procedures": procedures});
    let map = doc.as_object_mut().unwrap();
    if let Some(resources) = resources {
        map.insert("resources".into(), json!(resources));
    }
    if let Some(tracks) = tracks {
        map.insert("tracks".into(), json!(tracks));
    }
    if let Some(sheet) = sheet {
        map.insert("sheet".into(), sheet);
    }
    if let Some(presents) = presents {
        map.insert("presents".into(), presents);
    }
    if let Some(events) = events {
        map.insert("events".into(), events);
    }
    doc
}

fn resource(id: &str, label: &str, min: i64, max: i64, initial: i64) -> Value {
    json!({"id": id, "label": label, "min": min, "max": max, "initial": initial, "owner": "personal"})
}

fn track(id: &str, label: &str, min: i64, max: i64, initial: i64) -> Value {
    json!({"id": id, "label": label, "min": min, "max": max, "initial": initial})
}

fn inputs_n(names: &[&str]) -> Vec<Value> {
    names
        .iter()
        .map(|name| json!({"name": name, "type": "number"}))
        .collect()
}

fn inputs_e(rows: &[(&str, &str)]) -> Vec<Value> {
    rows.iter()
        .map(|(name, kind)| json!({"name": name, "type": kind}))
        .collect()
}

fn ins(names: &[&str]) -> Value {
    let mut map = Map::new();
    for name in names {
        map.insert((*name).into(), json!("in"));
    }
    Value::Object(map)
}

fn outputs_std() -> Vec<Value> {
    vec![
        json!({"name": "success", "type": "boolean"}),
        json!({"name": "total", "type": "number"}),
        json!({"name": "margin", "type": "number"}),
    ]
}

fn count_value(count: &Value) -> Value {
    if count.is_object() {
        count.clone()
    } else {
        json!({"lit": count.as_i64().unwrap_or(0)})
    }
}

fn value_of(spec: &Value) -> Value {
    if spec.is_object() {
        spec.clone()
    } else if let Some(flag) = spec.as_bool() {
        json!({"lit": flag, "type": "boolean"})
    } else if let Some(text) = spec.as_str() {
        json!({"lit": text, "type": "entity"})
    } else {
        json!({"lit": spec.as_i64().unwrap_or(0)})
    }
}

fn adjust_set(resource: &str, input: &str) -> Value {
    json!({"op": "adjust", "resource": resource, "set": {"ref": input}})
}

fn push_step(proc: &mut Value, step: Value) {
    proc.get_mut("steps")
        .and_then(Value::as_array_mut)
        .unwrap()
        .push(step);
}

fn push_output(proc: &mut Value, output: Value) {
    proc.get_mut("outputs")
        .and_then(Value::as_array_mut)
        .unwrap()
        .push(output);
}

fn effect_steps(effect: &Value) -> Vec<Value> {
    if !effect.is_object() {
        return vec![];
    }
    let kind = effect.get("kind").and_then(Value::as_str).unwrap_or("");
    let amount = effect.get("amount").and_then(Value::as_i64).unwrap_or(0);
    if kind == "adjust" {
        if let Some(resource) = effect.get("resource").and_then(Value::as_str) {
            return vec![json!({"op": "adjust", "resource": resource, "amount": {"lit": amount}})];
        }
    }
    if kind == "adjust_track" {
        if let Some(track) = effect.get("track").and_then(Value::as_str) {
            return vec![json!({"op": "adjust", "track": track, "amount": {"lit": amount}})];
        }
    }
    vec![]
}

fn first_cost(cost: Option<&Value>) -> Option<Value> {
    let map = cost.and_then(Value::as_object)?;
    for (resource, amount) in map {
        let amount = amount.as_i64().unwrap_or(0);
        if amount > 0 {
            return Some(json!([{"resource": resource, "amount": amount}]));
        }
    }
    None
}

fn rule_int(profile: &Value, key: &str, default: i64) -> i64 {
    profile
        .get("rules")
        .and_then(|rules| rules.get(key))
        .and_then(Value::as_i64)
        .unwrap_or(default)
}

fn rule_or(profile: &Value, key: &str, default: i64) -> i64 {
    let value = rule_int(profile, key, default);
    if value == 0 {
        default
    } else {
        value
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_i64().unwrap_or(0) != 0,
        Value::String(text) => !text.is_empty(),
        Value::Null => false,
        _ => true,
    }
}

fn ident(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(ch) if ch.is_ascii_alphabetic() || ch == '_' => {
            chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        }
        _ => false,
    }
}

fn title_case(name: &str) -> String {
    name.split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ember_ruleset_gets_a_check_and_an_attack() {
        let built = for_profile(&json!({"family": "ember"})).expect("ember procedures");
        let ids: Vec<_> = built["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap().to_string())
            .collect();
        assert!(ids.iter().any(|id| id == "check"));
        assert!(ids.iter().any(|id| id == "attack"));
    }
}
