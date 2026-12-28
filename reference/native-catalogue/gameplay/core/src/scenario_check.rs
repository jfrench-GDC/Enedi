//! Scenario checks the board save uses before it writes.
//!
//! A hard problem refuses the save and leaves the file alone. A warning is
//! advice. The messages match the editor's existing check so a repair still
//! names the same field.

use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const CLOCK_VERBS: &[&str] = &[
    "cast_off",
    "close_in",
    "draw",
    "wake",
    "note",
    "climate",
    "status",
    "emit_event",
    "unlock_ability",
    "break_item",
    "effect",
];
const VERB_PHASES: &[&str] = &["combat", "noncombat", "either"];
const VERB_PHASE_VERBS: &[&str] = &[
    "strike",
    "use_ability",
    "improvise",
    "react",
    "resolve_pending",
    "equip",
    "unequip",
    "roll_round",
    "glance",
    "look",
    "examine",
    "read",
    "study_mark",
    "recall_mark",
    "talk",
    "take",
];
const VERB_ALIASES: &[(&str, &str)] = &[
    ("study", "study_mark"),
    ("recall", "recall_mark"),
    ("resolve", "resolve_pending"),
];
const JOURNAL_TRIGGERS: &[&str] = &[
    "start",
    "enter",
    "read",
    "talk",
    "examine",
    "recall",
    "learn",
    "see_enemy",
    "defeat",
];
const LIGHT_STATUSES: &[&str] = &["pitch", "darkness", "fog", "dim", "lit"];
const ATTACK_SIDES: &[i64] = &[4, 6, 8, 10, 12, 20, 100];

/// Check a loaded scenario document. `context` is the kit, or a mapping with
/// `kit`, `rules`, `mechanics`, and `world`.
pub fn check_document(doc: &Value, context: &Value) -> Value {
    let mut issues = Vec::new();
    if let Some(problem) = row_shape(doc) {
        return json!({"ok": false, "issues": [problem], "warnings": []});
    }
    issues.extend(validate(doc, context));
    issues.extend(design_notes(doc));
    let mut hard = Vec::new();
    let mut warnings = Vec::new();
    for issue in issues {
        if issue.starts_with("warning:") {
            warnings.push(issue);
        } else {
            hard.push(issue);
        }
    }
    json!({
        "ok": hard.is_empty(),
        "issues": hard,
        "warnings": warnings,
    })
}

fn row_shape(doc: &Value) -> Option<String> {
    for key in ["locations", "items", "npcs", "encounters"] {
        for row in rows(doc, key) {
            if row
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .is_empty()
                && row
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .is_empty()
            {
                return Some(format!("row missing id/name: {row}"));
            }
        }
    }
    None
}

fn validate(doc: &Value, context: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    let start = text(doc.get("starting_location"));
    if start.is_empty() {
        issues.push("no starting_location set".into());
    } else if location(doc, &start).is_none() {
        issues.push(format!(
            "starting_location {} is not a defined location",
            py_repr(&start)
        ));
    } else {
        issues.extend(disconnected(doc, &start));
    }
    for enc in rows(doc, "encounters") {
        issues.extend(validate_encounter(doc, enc, context));
    }
    for fact in rows(doc, "facts") {
        if text(fact.get("text")).is_empty() {
            issues.push("a fact has no text".into());
        }
    }
    issues.extend(validate_environments(doc, context));
    issues.extend(validate_clocks(doc, context));
    if party_has_dice(doc) {
        issues.extend(validate_dice(doc, context));
    }
    issues.extend(validate_reactions(doc));
    issues.extend(validate_verb_phase(doc));
    issues.extend(validate_knife_mentions(doc));
    issues.extend(validate_objective_updates(doc));
    issues.extend(validate_journal(doc));
    if rows(doc, "objectives").is_empty() {
        issues.push("warning: no objectives defined".into());
    }
    issues
}

fn disconnected(doc: &Value, start: &str) -> Vec<String> {
    let Some(start_row) = location(doc, start) else {
        return Vec::new();
    };
    let start_id = text(start_row.get("id"));
    let mut reachable = HashSet::new();
    let mut queue = vec![start_id.clone()];
    reachable.insert(start_id.clone());
    while let Some(id) = queue.pop() {
        let Some(place) = location(doc, &id) else {
            continue;
        };
        for exit in as_list(place.get("exits")) {
            let dest = exit_id(&exit);
            if let Some(target) = location(doc, &dest) {
                let tid = text(target.get("id"));
                if reachable.insert(tid.clone()) {
                    queue.push(tid);
                }
            }
        }
    }
    for place in rows(doc, "locations") {
        let id = text(place.get("id"));
        if !id.is_empty() && !reachable.contains(&id) {
            let start_name = text(start_row.get("name"));
            let name = text(place.get("name"));
            return vec![format!(
                "location {} is unreachable from the starting location {}",
                py_repr(if name.is_empty() { &id } else { &name }),
                py_repr(if start_name.is_empty() {
                    &start_id
                } else {
                    &start_name
                })
            )];
        }
    }
    Vec::new()
}

fn validate_encounter(doc: &Value, enc: &Value, context: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    let name = text(enc.get("name"));
    let loc = text(enc.get("location"));
    if !loc.is_empty() && location(doc, &loc).is_none() {
        issues.push(format!(
            "encounter {} references unknown location {}",
            py_repr(&name),
            py_repr(&loc)
        ));
    }
    let enemies = enc
        .get("enemies")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if enemies.is_empty() && text(enc.get("trigger")).is_empty() {
        issues.push(format!(
            "encounter {} has no enemies and no trigger",
            py_repr(&name)
        ));
    }
    let pool_book = enemies_use_pool(context);
    for enemy in &enemies {
        if !enemy.is_object() {
            continue;
        }
        let who = text(enemy.get("name"));
        let who = if who.is_empty() { "?" } else { who.as_str() };
        let required: &[&str] = if pool_book || enemy.get("pool").is_some() {
            &["name", "hp"]
        } else {
            &["name", "hp", "ac"]
        };
        for req in required {
            if enemy.get(*req).is_none() {
                issues.push(format!(
                    "enemy in {} ({who}) missing {}",
                    py_repr(&name),
                    py_repr(req)
                ));
            }
        }
        let multi = enemy.get("attacks").is_some_and(|v| !is_empty_list(v))
            || enemy
                .get("attack_choice")
                .is_some_and(|v| !v.is_null() && v != &json!({}));
        if multi {
            for problem in validate_attacks(enemy) {
                issues.push(format!("enemy {who} in {}: {problem}", py_repr(&name)));
            }
        } else if pool_book || enemy.get("pool").is_some() {
            let has_pool = enemy
                .get("pool")
                .is_some_and(|v| !v.is_null() && !text(Some(v)).is_empty());
            let has_dice = enemy
                .get("damage")
                .is_some_and(|v| !v.is_null() && !text(Some(v)).is_empty());
            if !has_pool && !has_dice {
                issues.push(format!(
                    "enemy {who} in {} has no dice pool",
                    py_repr(&name)
                ));
            }
        } else if enemy.get("damage").is_none() {
            issues.push(format!(
                "enemy {who} in {} has no damage formula",
                py_repr(&name)
            ));
        }
    }
    issues
}

fn validate_attacks(enemy: &Value) -> Vec<String> {
    let attacks = enemy.get("attacks");
    let choice = enemy.get("attack_choice");
    if is_absent_attacks(attacks) && is_absent_choice(choice) {
        return Vec::new();
    }
    let mut issues = Vec::new();
    let mut ids = Vec::new();
    if is_absent_attacks(attacks) {
        issues.push("attack_choice needs attacks to choose from".into());
    } else if !attacks.is_some_and(Value::is_array) {
        issues.push("attacks must be a list".into());
    } else if let Some(list) = attacks.and_then(Value::as_array) {
        for (index, row) in list.iter().enumerate() {
            let n = index + 1;
            let Some(map) = row.as_object() else {
                issues.push(format!("attack {n} must be a mapping"));
                continue;
            };
            let aid = text(map.get("id"));
            if aid.is_empty() {
                issues.push(format!("attack {n} has no id"));
            } else if !attack_id_ok(&aid) {
                issues.push(format!(
                    "attack id {} must be lowercase letters, digits and dashes",
                    py_repr(&aid)
                ));
            } else if ids.iter().any(|seen| seen == &aid) {
                issues.push(format!("attack id {} is defined twice", py_repr(&aid)));
            } else {
                ids.push(aid.clone());
            }
            let label = if aid.is_empty() {
                format!("#{n}")
            } else {
                aid.clone()
            };
            let damage = text(map.get("damage"));
            if damage.is_empty() {
                issues.push(format!("attack {} has no damage formula", py_repr(&label)));
            } else if let Err(problem) = parse_formula(&damage) {
                issues.push(format!("attack {} damage: {problem}", py_repr(&label)));
            }
            if let Some(sanity) = map.get("sanity") {
                if !sanity.is_null() && sanity.as_i64().is_none() {
                    issues.push(format!(
                        "attack {} sanity must be a whole number",
                        py_repr(&label)
                    ));
                }
            }
        }
        if list.len() > 1 && is_absent_choice(choice) {
            issues.push("several attacks need an attack_choice to say which one is used".into());
        }
    }
    if is_absent_choice(choice) {
        return issues;
    }
    if enemy
        .get("attack_table")
        .is_some_and(|v| !v.is_null() && v != &json!({}) && v != &json!([]))
    {
        issues.push("attack_choice and attack_table are two selection rules; keep one".into());
    }
    let Some(choice) = choice.filter(|v| v.is_object()) else {
        issues.push("attack_choice must be a mapping with a die and a table".into());
        return issues;
    };
    let sides = parse_die(choice.get("die"));
    if sides.is_none() {
        let shown = choice
            .get("die")
            .map(py_repr_value)
            .unwrap_or_else(|| "None".into());
        let labels = ATTACK_SIDES
            .iter()
            .map(|s| format!("d{s}"))
            .collect::<Vec<_>>()
            .join(", ");
        issues.push(format!(
            "attack_choice die {shown} is not supported (use one of {labels})"
        ));
    }
    let table = choice.get("table");
    let Some(rows) = table
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
    else {
        issues.push("attack_choice table needs at least one row".into());
        return issues;
    };
    let mut seen: HashMap<i64, usize> = HashMap::new();
    for (index, row) in rows.iter().enumerate() {
        let n = index + 1;
        let Some(map) = row.as_object() else {
            issues.push(format!("attack_choice row {n} must be a mapping"));
            continue;
        };
        let reference = text(map.get("attack"));
        if reference.is_empty() {
            issues.push(format!("attack_choice row {n} names no attack"));
        } else if !ids.iter().any(|id| id == &reference) {
            issues.push(format!(
                "attack_choice row {n} names unknown attack {}",
                py_repr(&reference)
            ));
        }
        let Some((lo, hi)) = parse_range(map.get("range")) else {
            let shown = map
                .get("range")
                .map(py_repr_value)
                .unwrap_or_else(|| "None".into());
            issues.push(format!(
                "attack_choice row {n} range {shown} must be [from, to] whole numbers"
            ));
            continue;
        };
        if lo > hi {
            issues.push(format!(
                "attack_choice row {n} range {lo}-{hi} runs backwards"
            ));
            continue;
        }
        if let Some(sides) = sides {
            if lo < 1 || hi > sides {
                issues.push(format!(
                    "attack_choice row {n} range {lo}-{hi} falls outside 1-{sides}"
                ));
            }
        }
        let top = sides.map(|s| hi.min(s)).unwrap_or(hi);
        for face in lo.max(1)..=top {
            if let Some(first) = seen.get(&face) {
                issues.push(format!(
                    "attack_choice face {face} is covered by rows {first} and {n}"
                ));
            } else {
                seen.insert(face, n);
            }
        }
    }
    if let Some(sides) = sides {
        let missing: Vec<i64> = (1..=sides)
            .filter(|face| !seen.contains_key(face))
            .collect();
        if !missing.is_empty() {
            let word = if missing.len() == 1 { "face" } else { "faces" };
            issues.push(format!(
                "attack_choice leaves {word} {} uncovered on the d{sides}",
                spans(&missing)
            ));
        }
    }
    issues
}

fn validate_environments(doc: &Value, context: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    for loc in rows(doc, "locations") {
        let env = text(loc.get("environment")).to_ascii_lowercase();
        if env.is_empty() {
            continue;
        }
        if !known_status(&env, context) {
            let name = text(loc.get("name"));
            issues.push(format!(
                "location {} has environment {}, which is not a known status (darkness / fog / dim / lit) — it will behave as 'dim'",
                py_repr(&name),
                py_repr(&env)
            ));
        }
    }
    issues
}

fn validate_clocks(doc: &Value, context: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    let mut known: HashSet<String> = CLOCK_VERBS.iter().map(|v| (*v).to_string()).collect();
    if let Some(ops) = world(context).get("clock_ops").and_then(Value::as_object) {
        known.extend(ops.keys().cloned());
    }
    let encounters: HashSet<String> = rows(doc, "encounters")
        .iter()
        .map(|row| text(row.get("id")))
        .filter(|id| !id.is_empty())
        .collect();
    for loc in rows(doc, "locations") {
        let name = text(loc.get("name"));
        for beat in loc
            .get("clock")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            if !beat.is_object() {
                issues.push(format!(
                    "location {} has a clock beat that is not a mapping",
                    py_repr(&name)
                ));
                continue;
            }
            let verb = text(beat.get("do"));
            if verb.is_empty() {
                issues.push(format!(
                    "location {} has a clock beat with no do",
                    py_repr(&name)
                ));
                continue;
            }
            if !known.contains(&verb) {
                let mut listed: Vec<_> = known.iter().cloned().collect();
                listed.sort();
                issues.push(format!(
                    "location {} clock do {} is not supported (known: {})",
                    py_repr(&name),
                    py_repr(&verb),
                    listed.join(", ")
                ));
            }
            if verb == "climate" && text(beat.get("climate")).is_empty() {
                issues.push(format!(
                    "location {} clock climate needs a climate id",
                    py_repr(&name)
                ));
            }
            let when = beat.get("after_round");
            match as_int(when) {
                Some(n) if n > 0 => {}
                Some(_) => issues.push(format!(
                    "location {} clock after_round must be a positive int",
                    py_repr(&name)
                )),
                None if when.is_none() || when == Some(&json!(0)) || when == Some(&Value::Null) => {
                    issues.push(format!(
                        "location {} clock after_round must be a positive int",
                        py_repr(&name)
                    ));
                }
                None => issues.push(format!(
                    "location {} clock after_round {} is not an int",
                    py_repr(&name),
                    when.map(py_repr_value).unwrap_or_else(|| "None".into())
                )),
            }
            if verb == "note" && text(beat.get("text")).is_empty() {
                issues.push(format!(
                    "location {} clock note needs a text line",
                    py_repr(&name)
                ));
            }
            if verb == "draw" {
                let enc = {
                    let named = text(beat.get("encounter"));
                    if named.is_empty() {
                        text(loc.get("draws"))
                    } else {
                        named
                    }
                };
                if enc.is_empty() {
                    issues.push(format!(
                        "location {} clock draw needs draws: or encounter:",
                        py_repr(&name)
                    ));
                } else if !encounters.contains(&enc) {
                    issues.push(format!(
                        "location {} clock draw references unknown encounter {}",
                        py_repr(&name),
                        py_repr(&enc)
                    ));
                }
            }
            if verb == "cast_off" && text(loc.get("id")) != "the-dock" {
                issues.push(format!(
                    "location {} must not use cast_off (that verb belongs on the dock)",
                    py_repr(&name)
                ));
            }
        }
        let draws = text(loc.get("draws"));
        if !draws.is_empty() && !encounters.contains(&draws) {
            issues.push(format!(
                "location {} draws unknown encounter {}",
                py_repr(&name),
                py_repr(&draws)
            ));
        }
    }
    issues
}

fn validate_dice(doc: &Value, context: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    let rules = rules(context);
    let cap = rules
        .get("face_cap")
        .and_then(Value::as_i64)
        .or_else(|| mechanics(context).get("face_cap").and_then(Value::as_i64))
        .unwrap_or(1)
        .max(1);
    let budget = rules
        .get("point_budget")
        .and_then(Value::as_i64)
        .or_else(|| {
            mechanics(context)
                .get("point_budget")
                .and_then(Value::as_i64)
        })
        .unwrap_or(10);
    let attributes = attribute_list(context);
    for member in rows(doc, "party") {
        let dice = member
            .get("dice")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if dice.is_empty() {
            continue;
        }
        let mut totals: HashMap<String, i64> = HashMap::new();
        let mut shown = HashSet::new();
        for die in &dice {
            let id = text(die.get("id"));
            let id = if id.is_empty() { "die".into() } else { id };
            let faces = die
                .get("faces")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if faces.is_empty() {
                issues.push(format!("die {} has no faces", py_repr(&id)));
            }
            for (index, face) in faces.iter().enumerate() {
                let normalised = normalise_face(face);
                let pts: i64 = normalised.values().sum();
                if pts > cap {
                    issues.push(format!(
                        "die {} face {index} ({face}) has {pts} points, over the per-face cap of {cap}",
                        py_repr(&id)
                    ));
                }
                for (attr, value) in &normalised {
                    if *value < 0 {
                        issues.push(format!(
                            "die {} face {index} gives negative points to {}",
                            py_repr(&id),
                            py_repr(attr)
                        ));
                    }
                    *totals.entry(attr.clone()).or_insert(0) += *value;
                    shown.insert(attr.clone());
                }
            }
        }
        let total: i64 = totals.values().sum();
        let who = {
            let name = text(member.get("name"));
            if name.is_empty() {
                "a character".into()
            } else {
                name
            }
        };
        if total != budget {
            issues.push(format!(
                "{who}: dice faces total {total} points; level 1 is {budget}"
            ));
        }
        if !attributes.is_empty() {
            for (attr, points) in &totals {
                if *points != 0 && !attributes.iter().any(|known| known == attr) {
                    issues.push(format!(
                        "{who}: die face uses {}, which is not a stat (stats are {})",
                        py_repr(attr),
                        attributes.join(", ")
                    ));
                }
            }
        }
        for item in rows(doc, "items") {
            let item_name = text(item.get("name"));
            for ability in item
                .get("abilities")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
            {
                if !ability.is_object() {
                    continue;
                }
                if let Some(cost) = ability.get("cost").and_then(Value::as_object) {
                    for attr in cost.keys() {
                        if !shown.contains(attr) {
                            let ability_name = text(ability.get("name"));
                            let ability_name = if ability_name.is_empty() {
                                "?"
                            } else {
                                ability_name.as_str()
                            };
                            issues.push(format!(
                                "warning: ability {} on {} costs {}, but no die can roll {} — it can never be played",
                                py_repr(ability_name),
                                py_repr(&item_name),
                                py_repr(attr),
                                py_repr(attr)
                            ));
                        }
                    }
                }
            }
        }
    }
    issues
}

fn validate_reactions(doc: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    let mut seen = HashSet::new();
    for reaction in doc
        .get("reactions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        if !reaction.is_object() {
            issues.push("reaction entry is not a mapping".into());
            continue;
        }
        let id = text(reaction.get("id"));
        if id.is_empty() {
            issues.push("reaction missing an id".into());
            continue;
        }
        if !seen.insert(id.clone()) {
            issues.push(format!("duplicate reaction id {}", py_repr(&id)));
        }
        if reaction.get("cost").is_none_or(is_blank_value) {
            issues.push(format!("reaction {} has no dice cost", py_repr(&id)));
        }
        let defence = as_int(reaction.get("defence")).unwrap_or(0);
        if defence <= 0 {
            issues.push(format!("reaction {} has no defence value", py_repr(&id)));
        }
    }
    issues
}

fn validate_verb_phase(doc: &Value) -> Vec<String> {
    let Some(table) = doc.get("verb_phase") else {
        return Vec::new();
    };
    if table.is_null() || table == &json!({}) {
        return Vec::new();
    }
    let Some(map) = table.as_object() else {
        return vec!["verb_phase must map verb names to combat, noncombat, or either".into()];
    };
    let mut issues = Vec::new();
    for (verb, phase) in map {
        let name = VERB_ALIASES
            .iter()
            .find(|(alias, _)| *alias == verb)
            .map(|(_, canon)| *canon)
            .unwrap_or(verb.as_str());
        if !VERB_PHASE_VERBS.contains(&name) {
            issues.push(format!("verb_phase names unknown verb {}", py_repr(verb)));
        }
        let phase = text(Some(phase)).to_ascii_lowercase();
        if !VERB_PHASES.contains(&phase.as_str()) {
            issues.push(format!(
                "verb_phase {} must be one of {}",
                py_repr(verb),
                VERB_PHASES.join(", ")
            ));
        }
    }
    issues
}

fn validate_knife_mentions(doc: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    for npc in rows(doc, "npcs") {
        let Some(block) = npc
            .get("knife")
            .filter(|v| v.as_object().is_some_and(|map| !map.is_empty()))
        else {
            continue;
        };
        let who = {
            let name = text(npc.get("name"));
            if name.is_empty() {
                text(npc.get("id"))
            } else {
                name
            }
        };
        let topic = text(block.get("revealed_by")).to_ascii_lowercase();
        if topic.is_empty() {
            issues.push(format!(
                "warning: {} has knife routes but no mention (knife.revealed_by); the knife can be asked for from the start",
                py_repr(&who)
            ));
            continue;
        }
        let line = npc
            .get("lines")
            .and_then(Value::as_object)
            .and_then(|lines| lines.get(&topic))
            .map(|v| text(Some(v)))
            .unwrap_or_default();
        if topic != "ask" {
            issues.push(format!(
                "warning: {} knife.revealed_by {} is not a question topic; only 'ask' reveals the knife",
                py_repr(&who),
                py_repr(&topic)
            ));
        } else if line.is_empty() {
            issues.push(format!(
                "warning: {} knife.revealed_by {} has no authored line",
                py_repr(&who),
                py_repr(&topic)
            ));
        } else if !mentions_knife(&line) {
            issues.push(format!(
                "warning: {} line {} never mentions the knife",
                py_repr(&who),
                py_repr(&topic)
            ));
        }
    }
    issues
}

fn validate_objective_updates(doc: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    let fact_ids: HashSet<String> = rows(doc, "facts")
        .iter()
        .map(|row| text(row.get("id")))
        .filter(|id| !id.is_empty())
        .collect();
    let mut taught = HashSet::new();
    for key in ["items", "locations", "npcs", "encounters"] {
        for row in rows(doc, key) {
            collect_learned(row, &mut taught, 0);
        }
    }
    for obj in rows(doc, "objectives") {
        let Some(updates) = obj.get("updates") else {
            continue;
        };
        if updates.is_null() || updates == &json!([]) {
            continue;
        }
        let name = {
            let name = text(obj.get("name"));
            if name.is_empty() {
                "?".into()
            } else {
                name
            }
        };
        let Some(steps) = updates.as_array() else {
            issues.push(format!(
                "aim {} updates must be a list of {{requires_fact, description}}",
                py_repr(&name)
            ));
            continue;
        };
        for step in steps {
            let fid = text(step.get("requires_fact"));
            let wording = text(step.get("description"));
            if fid.is_empty() || wording.is_empty() {
                issues.push(format!(
                    "aim {} has an update missing its fact or wording",
                    py_repr(&name)
                ));
            } else if !fact_ids.contains(&fid) {
                issues.push(format!(
                    "aim {} update waits on unknown fact {}",
                    py_repr(&name),
                    py_repr(&fid)
                ));
            } else if !taught.contains(&fid) {
                issues.push(format!(
                    "warning: aim {} update waits on fact {}, which no item teaches; the wording never changes",
                    py_repr(&name),
                    py_repr(&fid)
                ));
            }
        }
    }
    issues
}

fn validate_journal(doc: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    let mut seen = HashSet::new();
    let features: HashSet<String> = rows(doc, "locations")
        .iter()
        .flat_map(|loc| {
            loc.get("features")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        })
        .filter_map(|feature| {
            let id = text(feature.get("id"));
            if id.is_empty() {
                None
            } else {
                Some(id)
            }
        })
        .collect();
    let fact_ids: HashSet<String> = rows(doc, "facts")
        .iter()
        .map(|row| text(row.get("id")))
        .filter(|id| !id.is_empty())
        .collect();
    let mut foes = HashSet::new();
    for enc in rows(doc, "encounters") {
        let id = text(enc.get("id"));
        if !id.is_empty() {
            foes.insert(id);
        }
        for foe in enc
            .get("enemies")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            for key in ["id", "name", "template_id"] {
                let value = text(foe.get(key));
                if !value.is_empty() {
                    foes.insert(value.to_ascii_lowercase().replace(' ', "-"));
                    foes.insert(value);
                }
            }
        }
    }
    for entry in rows(doc, "journal") {
        let eid = text(entry.get("id"));
        if eid.is_empty() {
            issues.push("journal entry without an id".into());
            continue;
        }
        if !seen.insert(eid.clone()) {
            issues.push(format!("journal entry {} is authored twice", py_repr(&eid)));
        }
        if text(entry.get("text")).is_empty() {
            issues.push(format!("journal entry {} has no text", py_repr(&eid)));
        }
        let Some(unlock) = entry
            .get("unlock")
            .filter(|v| v.as_object().is_some_and(|map| !map.is_empty()))
        else {
            issues.push(format!(
                "journal entry {} has no unlock trigger",
                py_repr(&eid)
            ));
            continue;
        };
        let on = {
            let named = text(unlock.get("on"));
            if named.is_empty() {
                text(unlock.get("true"))
            } else {
                named
            }
        };
        if !JOURNAL_TRIGGERS.contains(&on.as_str()) {
            issues.push(format!(
                "journal entry {} has unknown trigger {}",
                py_repr(&eid),
                py_repr(&on)
            ));
            continue;
        }
        match on.as_str() {
            "enter" => {
                let reference = text(unlock.get("location"));
                if reference.is_empty() || location(doc, &reference).is_none() {
                    issues.push(format!(
                        "journal entry {} enter trigger names unknown location {}",
                        py_repr(&eid),
                        py_repr(&reference)
                    ));
                }
            }
            "read" => {
                let reference = text(unlock.get("item"));
                if reference.is_empty() || item(doc, &reference).is_none() {
                    issues.push(format!(
                        "journal entry {} read trigger names unknown item {}",
                        py_repr(&eid),
                        py_repr(&reference)
                    ));
                }
            }
            "talk" => {
                let reference = text(unlock.get("npc"));
                if reference.is_empty() || npc(doc, &reference).is_none() {
                    issues.push(format!(
                        "journal entry {} talk trigger names unknown npc {}",
                        py_repr(&eid),
                        py_repr(&reference)
                    ));
                }
            }
            "examine" | "recall" => {
                let reference = text(unlock.get("feature"));
                if !features.contains(&reference) {
                    issues.push(format!(
                        "journal entry {} {on} trigger names unknown feature {}",
                        py_repr(&eid),
                        py_repr(&reference)
                    ));
                }
            }
            "learn" => {
                let reference = text(unlock.get("fact"));
                if !fact_ids.contains(&reference) {
                    issues.push(format!(
                        "journal entry {} learn trigger names unknown fact {}",
                        py_repr(&eid),
                        py_repr(&reference)
                    ));
                }
            }
            "see_enemy" | "defeat" => {
                let reference = text(unlock.get("enemy"));
                if reference.is_empty() {
                    issues.push(format!(
                        "journal entry {} {on} trigger names no enemy",
                        py_repr(&eid)
                    ));
                } else if !foes.contains(&reference) {
                    issues.push(format!(
                        "warning: journal entry {} {on} trigger names enemy {}, which no encounter holds",
                        py_repr(&eid),
                        py_repr(&reference)
                    ));
                }
            }
            _ => {}
        }
    }
    for entry in rows(doc, "journal") {
        let parent = text(entry.get("expands"));
        if !parent.is_empty() && !seen.contains(&parent) {
            issues.push(format!(
                "journal entry {} expands unknown entry {}",
                py_repr(&text(entry.get("id"))),
                py_repr(&parent)
            ));
        }
    }
    issues
}

fn design_notes(doc: &Value) -> Vec<String> {
    let mut notes = Vec::new();
    let mut locations = HashMap::new();
    for loc in rows(doc, "locations") {
        let id = text(loc.get("id"));
        if !id.is_empty() {
            locations.insert(id, loc.clone());
        }
    }
    let mut open_at: HashMap<String, Vec<String>> = HashMap::new();
    for item in rows(doc, "items") {
        let name = {
            let named = text(item.get("name"));
            if !named.is_empty() {
                named
            } else {
                let id = text(item.get("id"));
                if id.is_empty() {
                    "an item".into()
                } else {
                    id
                }
            }
        };
        let at = text(item.get("at"));
        let feature = text(item.get("feature"));
        if at.is_empty() {
            continue;
        }
        let Some(loc) = locations.get(&at) else {
            notes.push(format!(
                "warning: {name} is at {}, which is not a location",
                py_repr(&at)
            ));
            continue;
        };
        let places: Vec<String> = loc
            .get("features")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|row| text(row.get("id")))
            .filter(|id| !id.is_empty())
            .collect();
        if !feature.is_empty() && !places.iter().any(|id| id == &feature) {
            notes.push(format!(
                "warning: {name} is at place {}, which is not on {}",
                py_repr(&feature),
                text(loc.get("name"))
            ));
        }
        if item.get("tucked").and_then(Value::as_bool) == Some(true) && feature.is_empty() {
            notes.push(format!(
                "warning: {name} is tucked away but not at a place, so a closer look cannot find it"
            ));
        }
        if !places.is_empty() && feature.is_empty() {
            notes.push(format!(
                "warning: {name} is at {} but not at a place, so a look cannot reveal it",
                text(loc.get("name"))
            ));
        }
        if item.get("tucked").and_then(Value::as_bool) != Some(true) {
            open_at.entry(at).or_default().push(name);
        }
    }
    for (at, names) in open_at {
        if names.len() > 1 {
            let locname = locations
                .get(&at)
                .map(|loc| text(loc.get("name")))
                .filter(|name| !name.is_empty())
                .unwrap_or(at);
            notes.push(format!(
                "warning: {locname} has {} things in the open ({}). A successful look would put all of them within reach.",
                names.len(),
                names.join(", ")
            ));
        }
    }
    notes.extend(reference_notes(doc));
    notes
}

fn reference_notes(doc: &Value) -> Vec<String> {
    let mut notes = Vec::new();
    let tables = [
        ("locations", "place"),
        ("items", "thing"),
        ("npcs", "person"),
        ("facts", "secret"),
        ("encounters", "threat"),
    ];
    let mut ids: HashMap<&str, HashMap<String, Value>> = HashMap::new();
    for (key, label) in tables {
        let mut seen = HashSet::new();
        let mut table = HashMap::new();
        for row in rows(doc, key) {
            let id = text(row.get("id"));
            if id.is_empty() {
                continue;
            }
            if !seen.insert(id.clone()) {
                notes.push(format!("warning: duplicate {label} id {}", py_repr(&id)));
            }
            table.insert(id, row.clone());
        }
        ids.insert(key, table);
    }
    let locations = ids.get("locations").cloned().unwrap_or_default();
    for loc in locations.values() {
        for exit in as_list(loc.get("exits")) {
            let dest = exit_id(&exit);
            if !locations.contains_key(&dest) {
                let name = {
                    let named = text(loc.get("name"));
                    if named.is_empty() {
                        text(loc.get("id"))
                    } else {
                        named
                    }
                };
                notes.push(format!(
                    "warning: {name} has an exit to {}, which is not a place",
                    py_repr(&dest)
                ));
            }
        }
    }
    let items = ids.get("items").cloned().unwrap_or_default();
    for item in items.values() {
        let at = text(item.get("at"));
        let feature = text(item.get("feature"));
        let name = {
            let named = text(item.get("name"));
            if named.is_empty() {
                text(item.get("id"))
            } else {
                named
            }
        };
        if !at.is_empty() && !locations.contains_key(&at) {
            notes.push(format!(
                "warning: {name} is at {}, which is not a place",
                py_repr(&at)
            ));
        }
        if let Some(loc) = locations.get(&at) {
            if !feature.is_empty() {
                let places: HashSet<String> = loc
                    .get("features")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|row| text(row.get("id")))
                    .collect();
                if !places.contains(&feature) {
                    notes.push(format!(
                        "warning: {name} is at place {}, which is not on {}",
                        py_repr(&feature),
                        text(loc.get("name"))
                    ));
                }
            }
        }
    }
    let facts = ids.get("facts").cloned().unwrap_or_default();
    let npcs = ids.get("npcs").cloned().unwrap_or_default();
    for fact in facts.values() {
        for who in as_list(fact.get("known_by")) {
            let who = text(Some(&who));
            if !npcs.contains_key(&who) {
                notes.push(format!(
                    "warning: secret {} is known by {}, which is not a person",
                    py_repr(&text(fact.get("id"))),
                    py_repr(&who)
                ));
            }
        }
    }
    for npc in npcs.values() {
        let location = {
            let at = text(npc.get("location"));
            if at.is_empty() {
                text(npc.get("at"))
            } else {
                at
            }
        };
        let name = {
            let named = text(npc.get("name"));
            if named.is_empty() {
                text(npc.get("id"))
            } else {
                named
            }
        };
        if !location.is_empty() && !locations.contains_key(&location) {
            notes.push(format!(
                "warning: {name} is at {}, which is not a place",
                py_repr(&location)
            ));
        }
        for fid in as_list(npc.get("reacts_to")) {
            let fid = text(Some(&fid));
            if !facts.contains_key(&fid) {
                notes.push(format!(
                    "warning: {name} reacts to {}, which is not a secret",
                    py_repr(&fid)
                ));
            }
        }
    }
    let encounters = ids.get("encounters").cloned().unwrap_or_default();
    for threat in encounters.values() {
        let location = {
            let at = text(threat.get("location"));
            if at.is_empty() {
                text(threat.get("at"))
            } else {
                at
            }
        };
        if !location.is_empty() && !locations.contains_key(&location) {
            let name = {
                let named = text(threat.get("name"));
                if named.is_empty() {
                    text(threat.get("id"))
                } else {
                    named
                }
            };
            notes.push(format!(
                "warning: {name} is at {}, which is not a place",
                py_repr(&location)
            ));
        }
    }
    notes
}

fn parse_formula(formula: &str) -> Result<(), String> {
    let text = formula.trim();
    let lower = text.to_ascii_lowercase();
    let Some(d_at) = lower.find('d') else {
        return Err(format!("Malformed dice formula: {}", py_repr(formula)));
    };
    let count_text = &lower[..d_at];
    let count = if count_text.is_empty() {
        1
    } else {
        count_text
            .parse::<i64>()
            .map_err(|_| format!("Malformed dice formula: {}", py_repr(formula)))?
    };
    let rest = &lower[d_at + 1..];
    let sides_end = rest
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(rest.len());
    if sides_end == 0 {
        return Err(format!("Malformed dice formula: {}", py_repr(formula)));
    }
    let sides: i64 = rest[..sides_end]
        .parse()
        .map_err(|_| format!("Malformed dice formula: {}", py_repr(formula)))?;
    let mut tail = rest[sides_end..].trim().to_string();
    let mut modifier = 0;
    if tail.starts_with('+') || tail.starts_with('-') {
        let sign = if tail.starts_with('-') { -1 } else { 1 };
        let digits: String = tail
            .chars()
            .skip(1)
            .take_while(|ch| ch.is_ascii_digit())
            .collect();
        if digits.is_empty() {
            return Err(format!("Malformed dice formula: {}", py_repr(formula)));
        }
        modifier = sign * digits.parse::<i64>().unwrap_or(0);
        tail = tail[1 + digits.len()..].trim().to_string();
    }
    let mut keep_high = 0;
    let mut keep_low = 0;
    if let Some(rest) = tail.strip_prefix("kh") {
        keep_high = rest
            .trim()
            .parse()
            .map_err(|_| format!("Malformed dice formula: {}", py_repr(formula)))?;
        tail.clear();
    } else if let Some(rest) = tail.strip_prefix("kl") {
        keep_low = rest
            .trim()
            .parse()
            .map_err(|_| format!("Malformed dice formula: {}", py_repr(formula)))?;
        tail.clear();
    }
    if !tail.is_empty() {
        return Err(format!("Malformed dice formula: {}", py_repr(formula)));
    }
    let _ = modifier;
    if sides < 1 {
        return Err("Dice must have at least 1 side".into());
    }
    if count < 1 {
        return Err("Must roll at least 1 die".into());
    }
    if keep_high > 0 && keep_low > 0 {
        return Err("Specify only one of kh (keep-highest) or kl (keep-lowest)".into());
    }
    if keep_high > count {
        return Err(format!(
            "kh {keep_high} exceeds the number of dice ({count})"
        ));
    }
    if keep_low > count {
        return Err(format!(
            "kl {keep_low} exceeds the number of dice ({count})"
        ));
    }
    Ok(())
}

fn parse_die(value: Option<&Value>) -> Option<i64> {
    let sides = match value {
        Some(Value::Number(n)) => n.as_i64()?,
        Some(Value::String(text)) => {
            let lower = text.trim().to_ascii_lowercase();
            let digits = lower
                .strip_prefix('d')
                .or_else(|| lower.strip_prefix("1d"))?;
            digits.parse().ok()?
        }
        _ => return None,
    };
    ATTACK_SIDES.contains(&sides).then_some(sides)
}

fn parse_range(value: Option<&Value>) -> Option<(i64, i64)> {
    match value {
        Some(Value::Number(n)) => n.as_i64().map(|v| (v, v)),
        Some(Value::Array(items)) if items.len() == 1 || items.len() == 2 => {
            if items.iter().any(|item| item.as_i64().is_none()) {
                return None;
            }
            Some((items[0].as_i64()?, items[items.len() - 1].as_i64()?))
        }
        Some(Value::String(text)) => {
            let cleaned = text.replace('–', "-");
            let parts: Vec<_> = cleaned.split('-').map(str::trim).collect();
            if parts.len() == 1 {
                parts[0].parse().ok().map(|v| (v, v))
            } else if parts.len() == 2 {
                Some((parts[0].parse().ok()?, parts[1].parse().ok()?))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn spans(faces: &[i64]) -> String {
    let mut out = Vec::new();
    let mut start = faces[0];
    let mut prev = faces[0];
    for face in faces
        .iter()
        .copied()
        .skip(1)
        .chain(std::iter::once(i64::MIN))
    {
        if face == prev + 1 {
            prev = face;
            continue;
        }
        out.push(if start == prev {
            start.to_string()
        } else {
            format!("{start}-{prev}")
        });
        if face != i64::MIN {
            start = face;
            prev = face;
        }
    }
    out.join(", ")
}

fn attack_id_ok(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    id.len() <= 40 && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

fn known_status(value: &str, context: &Value) -> bool {
    if let Some(climates) = world(context).get("climates") {
        if let Some(map) = climates.as_object() {
            return map.keys().any(|key| key.eq_ignore_ascii_case(value));
        }
        if let Some(list) = climates.as_array() {
            return list.iter().any(|row| {
                text(row.get("id")).eq_ignore_ascii_case(value)
                    || text(Some(row)).eq_ignore_ascii_case(value)
            });
        }
    }
    LIGHT_STATUSES.contains(&value)
}

fn enemies_use_pool(context: &Value) -> bool {
    let rules = rules(context);
    rules.get("enemy_pool").and_then(Value::as_bool) == Some(true)
        || mechanics(context)
            .get("enemy_pool")
            .and_then(Value::as_bool)
            == Some(true)
}

fn party_has_dice(doc: &Value) -> bool {
    rows(doc, "party").iter().any(|member| {
        member
            .get("dice")
            .and_then(Value::as_array)
            .is_some_and(|dice| !dice.is_empty())
    })
}

fn attribute_list(context: &Value) -> Vec<String> {
    for source in [rules(context), mechanics(context), kit(context)] {
        if let Some(list) = source.get("attributes").and_then(Value::as_array) {
            return list
                .iter()
                .map(|v| text(Some(v)))
                .filter(|v| !v.is_empty())
                .collect();
        }
    }
    Vec::new()
}

fn kit(context: &Value) -> &Value {
    context.get("kit").unwrap_or(context)
}

fn rules(context: &Value) -> &Value {
    context.get("rules").unwrap_or(&Value::Null)
}

fn mechanics(context: &Value) -> &Value {
    context.get("mechanics").unwrap_or(&Value::Null)
}

fn world(context: &Value) -> &Value {
    context.get("world").unwrap_or(&Value::Null)
}

pub fn kit_tables(context: &Value) -> &Value {
    kit(context)
}

fn rows<'a>(doc: &'a Value, key: &str) -> Vec<&'a Value> {
    doc.get(key)
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter(|row| row.is_object()).collect())
        .unwrap_or_default()
}

fn location<'a>(doc: &'a Value, key: &str) -> Option<&'a Value> {
    lookup(doc, "locations", key)
}

fn item<'a>(doc: &'a Value, key: &str) -> Option<&'a Value> {
    lookup(doc, "items", key)
}

fn npc<'a>(doc: &'a Value, key: &str) -> Option<&'a Value> {
    lookup(doc, "npcs", key)
}

fn lookup<'a>(doc: &'a Value, table: &str, key: &str) -> Option<&'a Value> {
    let rows = doc.get(table).and_then(Value::as_array)?;
    if let Some(row) = rows.iter().find(|row| text(row.get("id")) == key) {
        return Some(row);
    }
    let low = key.to_ascii_lowercase();
    rows.iter().find(|row| {
        text(row.get("id")).eq_ignore_ascii_case(&low)
            || text(row.get("name")).eq_ignore_ascii_case(&low)
    })
}

fn collect_learned(node: &Value, out: &mut HashSet<String>, depth: usize) {
    if depth > 12 {
        return;
    }
    match node {
        Value::Object(map) => {
            for (key, value) in map {
                if key == "learn" {
                    for item in as_list(Some(value)) {
                        let id = text(Some(&item));
                        if !id.is_empty() {
                            out.insert(id);
                        }
                    }
                } else {
                    collect_learned(value, out, depth + 1);
                }
            }
        }
        Value::Array(rows) => {
            for row in rows {
                collect_learned(row, out, depth + 1);
            }
        }
        _ => {}
    }
}

fn normalise_face(face: &Value) -> HashMap<String, i64> {
    if face.is_null()
        || face == &json!(false)
        || face == &json!(0)
        || face == &json!({})
        || text(Some(face)).eq_ignore_ascii_case("blank")
    {
        return HashMap::new();
    }
    let Some(map) = face.as_object() else {
        return HashMap::new();
    };
    map.iter()
        .filter_map(|(key, value)| as_int(Some(value)).map(|n| (key.clone(), n)))
        .collect()
}

fn mentions_knife(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    for word in ["knife", "blade"] {
        let mut start = 0;
        while let Some(at) = lower[start..].find(word) {
            let index = start + at;
            let before = index == 0 || !lower.as_bytes()[index - 1].is_ascii_alphanumeric();
            let after = index + word.len() == lower.len()
                || !lower.as_bytes()[index + word.len()].is_ascii_alphanumeric();
            if before && after {
                return true;
            }
            start = index + 1;
        }
    }
    false
}

fn as_list(value: Option<&Value>) -> Vec<Value> {
    match value {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(rows)) => rows.clone(),
        Some(other) => vec![other.clone()],
    }
}

fn exit_id(exit: &Value) -> String {
    if let Some(id) = exit.as_str() {
        id.to_string()
    } else {
        text(exit.get("id"))
    }
}

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

fn as_int(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(Value::String(text)) => text.trim().parse().ok(),
        _ => None,
    }
}

fn is_empty_list(value: &Value) -> bool {
    value.is_null() || value == &json!([]) || value == &json!({})
}

fn is_absent_attacks(value: Option<&Value>) -> bool {
    matches!(value, None | Some(Value::Null)) || value == Some(&json!([]))
}

fn is_absent_choice(value: Option<&Value>) -> bool {
    matches!(value, None | Some(Value::Null))
        || value == Some(&json!({}))
        || value == Some(&json!([]))
}

fn is_blank_value(value: &Value) -> bool {
    value.is_null() || value == &json!("") || value == &json!({}) || value == &json!([])
}

fn py_repr(text: &str) -> String {
    format!("'{text}'")
}

fn py_repr_value(value: &Value) -> String {
    match value {
        Value::String(text) => py_repr(text),
        Value::Null => "None".into(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_covered_twice_is_refused() {
        let doc = json!({
            "starting_location": "quay",
            "locations": [{"id": "quay", "name": "Quay", "exits": []}],
            "objectives": [{"name": "Leave"}],
            "encounters": [{
                "id": "watch",
                "name": "Watch",
                "location": "quay",
                "enemies": [{
                    "name": "Guard",
                    "hp": 4,
                    "ac": 10,
                    "attacks": [
                        {"id": "jab", "name": "Jab", "damage": "1d4"},
                        {"id": "hook", "name": "Hook", "damage": "1d6"}
                    ],
                    "attack_choice": {
                        "die": "d6",
                        "table": [
                            {"range": [1, 5], "attack": "jab"},
                            {"range": [5, 6], "attack": "hook"}
                        ]
                    }
                }]
            }]
        });
        let checked = check_document(&doc, &json!({}));
        assert_eq!(checked["ok"], false);
        let issues = checked["issues"].to_string();
        assert!(issues.contains("covered by rows 1 and 2"), "{issues}");
    }
}
