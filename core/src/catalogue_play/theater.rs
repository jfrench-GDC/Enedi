//! How the desk shows a roll: which dice tumble, what they needed, and what
//! each outcome would mean.

use serde_json::{json, Value};

use super::lines::{first, printed};
use super::value::*;

fn or(value: &Value, other: &str) -> String {
    if truthy(value) {
        printed(value)
    } else {
        other.to_string()
    }
}

/// The value, or null when it is empty.
fn some(value: String) -> Value {
    if value.is_empty() {
        Value::Null
    } else {
        json!(value)
    }
}

fn one(face: &Value) -> Value {
    if face.is_null() {
        json!([])
    } else {
        json!([face])
    }
}

fn landed(success: bool) -> &'static str {
    if success {
        "success"
    } else {
        "fail"
    }
}

fn outcome(res: &Value) -> String {
    match (&res["level"], &res["success"]) {
        (level, _) if truthy(level) => printed(level),
        (_, Value::Bool(success)) => landed(*success).into(),
        _ => String::new(),
    }
}

/// An outcome that names no band falls back to whether it worked.
fn banded(res: &Value) -> String {
    let named = outcome(res);
    if (named.is_empty() || named == "tie") && !res["success"].is_null() {
        landed(truthy(&res["success"])).into()
    } else {
        named
    }
}

fn from_gate(gate: &Value, family: &str) -> Value {
    let mut out = gate.clone();
    let target = [&gate["effective_dc"], &gate["base_dc"]]
        .into_iter()
        .find(|value| truthy(value))
        .unwrap_or(&gate["base_dc"]);
    for (key, value) in [
        ("family", json!(family)),
        ("mode", json!("d20")),
        ("action", json!(first(gate, &["action", "ability"], ""))),
        ("outcome", json!(or(&gate["outcome"], ""))),
        ("natural", gate["d20"].clone()),
        ("target", target.clone()),
        ("dice", one(&gate["d20"])),
        ("note", json!(or(&gate["note"], ""))),
    ] {
        out[key] = value;
    }
    for key in [
        "total",
        "d20",
        "proficiency",
        "excess",
        "effective_dc",
        "partial",
        "ability",
        "sfx",
        "omen",
        "base_dc",
    ] {
        out[key] = gate[key].clone();
    }
    if !truthy(&gate["bands"]) {
        out["bands"] = json!({});
    }
    out
}

fn from_check(result: &Value, family: &str) -> Value {
    let res = &result["result"];
    let family = [family.to_string(), text(&res["family"])]
        .into_iter()
        .find(|name| !name.is_empty())
        .unwrap_or_else(|| text(&result["family"]))
        .to_lowercase();
    let ability = if truthy(&result["ability"]) {
        printed(&result["ability"])
    } else {
        or(&res["ability"], "check")
    };
    let note = first(result, &["note", "text"], "");
    let faces = rows(&res["dice"]);
    let named = |other: &str| either(family.clone(), other);
    let mut out = if matches!(family.as_str(), "brp" | "coc7") || !res["tens"].is_null() {
        percentile(res, &named("brp"))
    } else if matches!(family.as_str(), "fate" | "contextbound") {
        fudge(res, &family)
    } else if family == "quorum" {
        d6(res)
    } else if faces.len() == 4
        && faces
            .iter()
            .all(|face| face.is_number() && whole(face).abs() <= 1)
    {
        fudge(res, &named("fate"))
    } else if matches!(family.as_str(), "storyteller" | "pool") || counts_hits(res) {
        hits(
            res,
            &named(if res["successes"].is_null() {
                "pool"
            } else {
                "storyteller"
            }),
        )
    } else {
        let dc = if truthy(&result["dc"]) {
            &result["dc"]
        } else {
            &res["dc"]
        };
        d20(res, dc, &named("ember"))
    };
    out["action"] = json!(ability);
    out["ability"] = json!(ability);
    out["note"] = json!(note);
    out
}

/// Whether the check counted dice that reached a number.
fn counts_hits(res: &Value) -> bool {
    let faces = rows(&res["dice"]);
    if faces.is_empty()
        || (res["successes"].is_null() && res["hits"].is_null() && res.get("sides").is_none())
    {
        return false;
    }
    let numbers = faces.iter().all(Value::is_number);
    let fudged = numbers && faces.iter().all(|face| whole(face).abs() <= 1);
    !fudged && numbers && faces.iter().all(|face| whole(face) >= 1)
}

fn hits(res: &Value, family: &str) -> Value {
    let faces: Vec<i64> = rows(&res["dice"])
        .iter()
        .filter(|face| face.is_number())
        .map(whole)
        .collect();
    let set = |value: &Value| !value.is_null() && *value != "";
    let asked = if res["difficulty"].is_null() {
        &res["dc"]
    } else {
        &res["difficulty"]
    };
    let counted = [&res["successes"], &res["total"]]
        .into_iter()
        .find(|value| !value.is_null());
    let storyteller = family == "storyteller";
    let (sides, threshold, on, successes);
    if storyteller {
        sides = 10;
        threshold = if set(asked) { whole(asked) } else { 6 };
        on = threshold;
        successes = counted.map_or(0, whole);
    } else {
        sides = match whole(&res["sides"]) {
            0 => 6,
            sides => sides.clamp(2, 100),
        };
        let reach = |other: i64| match whole(&res["success_on"]) {
            0 => other,
            on => on,
        };
        threshold = if set(asked) {
            whole(asked)
        } else {
            reach(sides)
        };
        on = reach(threshold);
        successes = match (&res["hits"], counted) {
            (Value::Array(hits), _) => hits.len() as i64,
            (_, Some(counted)) => whole(counted),
            _ => faces.iter().filter(|face| **face >= on).count() as i64,
        };
    }
    let bands = if family == "pool" {
        let need = whole(&res["need"]).max(i64::from(!truthy(&res["need"])));
        let many = if need == 1 { "" } else { "s" };
        json!({
            "exceptional": format!("Well above the {need} hit{many} needed."),
            "success": format!("At least {need} face{many} ≥ {on}."),
            "fail": format!("Fewer than {need} hit{many} on {on}+."),
        })
    } else {
        json!({
            "exceptional": "Five or more successes — exceptional.",
            "complete": "Three or more successes.",
            "marginal": "One or two successes.",
            "success": format!("At least one face ≥ {on}."),
            "fail": format!("No faces reached {on}."),
            "botch": "No successes left and a 1 — botch.",
        })
    };
    // No single face stands for the pool, so the desk tumbles all of it.
    json!({
        "family": family, "mode": "hits", "outcome": banded(res), "total": successes,
        "successes": successes, "target": threshold, "difficulty": threshold, "success_on": on,
        "dice": faces, "sides": sides, "pool": faces.len(), "effective_dc": threshold,
        "bands": bands, "margin": res["margin"], "raw_successes": res["raw_successes"],
        "ones": res["ones"], "again": res["again"], "hits": res["hits"], "need": res["need"],
        "read": res["read"],
    })
}

fn d20(res: &Value, dc: &Value, family: &str) -> Value {
    let target = if !dc.is_null() {
        dc
    } else if truthy(&res["dc"]) {
        &res["dc"]
    } else {
        &res["difficulty"]
    };
    let target = if target.is_string() {
        &Value::Null
    } else {
        target
    };
    let bands = if target.is_null() {
        json!({"success": "Succeed.", "fail": "Fail."})
    } else {
        let dc = printed(target);
        json!({"success": format!("Clear DC {dc}."), "fail": format!("Below DC {dc}.")})
    };
    json!({
        "family": family, "mode": "d20", "outcome": banded(res), "natural": res["natural"],
        "total": res["total"], "target": target, "dice": one(&res["natural"]),
        "d20": res["natural"], "modifier": res["modifier"], "proficiency": res["modifier"],
        "effective_dc": target, "bands": bands, "margin": res["margin"],
    })
}

fn percentile(res: &Value, family: &str) -> Value {
    let roll = res.get("roll").unwrap_or(&res["natural"]);
    let value = &res["value"];
    let cut = |by: i64| {
        if truthy(value) {
            (whole(value).div_euclid(by)).to_string()
        } else {
            "-".into()
        }
    };
    let rated = printed(value);
    let grades = json!({
        "critical": "01 - critical",
        "extreme": format!("<= {} - extreme", cut(5)),
        "hard": format!("<= {} - hard", cut(2)),
        "regular": format!("<= {rated} - regular"),
        "fail": format!("> {rated} - fail"),
        "fumble": "96-00 - fumble",
    });
    let target = if truthy(&res["dc"]) {
        &res["dc"]
    } else {
        value
    };
    json!({
        "family": family, "mode": "percentile",
        "outcome": or(&res["level"], landed(truthy(&res["success"]))),
        "natural": roll, "total": roll, "target": target, "dice": one(roll), "d20": roll,
        "value": value,
        "difficulty": if truthy(&res["difficulty"]) { res["difficulty"].clone() }
                      else { json!("regular") },
        "grades": grades, "bands": grades, "tens": res["tens"], "units": res["units"],
        "effective_dc": target,
    })
}

fn fudge(res: &Value, family: &str) -> Value {
    let faces = rows(&res["dice"]);
    let against = match &res["difficulty"] {
        Value::String(_) => json!(0),
        other => other.clone(),
    };
    let ladder = json!({
        "fail": "Fail (negative shifts)", "tie": "Tie (0 shifts)",
        "success": "Succeed (1-2 shifts)", "style": "Succeed with style (3+)",
    });
    let glyphs: String = faces
        .iter()
        .map(|face| match whole(face) {
            -1 => '-',
            0 => '.',
            1 => '+',
            _ => '?',
        })
        .collect();
    json!({
        "family": family, "mode": "fudge",
        "outcome": or(&res["level"], landed(truthy(&res["success"]))),
        "natural": res["natural"], "total": res["total"], "target": against, "dice": faces,
        "d20": either(glyphs, "...."),
        "shifts": res.get("shifts").unwrap_or(&res["margin"]),
        "invokes": res["invokes"], "skill": res["skill"], "ladder": ladder, "bands": ladder,
        "effective_dc": against, "modifier": res["modifier"],
    })
}

fn d6(res: &Value) -> Value {
    let target = match &res["difficulty"] {
        Value::String(_) => Value::Null,
        other => other.clone(),
    };
    let (won, lost) = if target.is_null() {
        ("Retrieve succeeds.".into(), "Retrieve fails.".into())
    } else {
        let opacity = printed(&target);
        (
            format!("Beat opacity {opacity}."),
            format!("Opacity {opacity} holds."),
        )
    };
    json!({
        "family": "quorum", "mode": "d6", "outcome": outcome(res), "natural": res["natural"],
        "total": res["total"], "target": target, "dice": one(&res["natural"]),
        "d20": res["natural"],
        "bands": {"success": won, "fail": lost, "style": "Clean retrieve - style."},
        "effective_dc": target, "modifier": res["modifier"], "margin": res["margin"],
    })
}

/// A blow the player strikes, with a weapon or a bare fist.
fn struck(blow: &Value, what: &str, family: &str, fist: bool) -> Value {
    let hit = truthy(&blow["hit"]);
    let natural = &blow[if fist { "d20" } else { "natural" }];
    let ended = if !fist && truthy(&blow["fumble"]) {
        "fail"
    } else if truthy(&blow["critical"]) {
        "crit"
    } else {
        landed(hit)
    };
    let note = if hit && truthy(&blow["damage"]) {
        format!("{} damage", printed(&blow["damage"]))
    } else {
        String::new()
    };
    let named = if fist { "fist" } else { "strike" };
    let hurt = if note.is_empty() {
        String::new()
    } else {
        format!(" {note}.")
    };
    json!({
        "family": family, "mode": "d20", "action": what, "outcome": ended, "natural": natural,
        "total": if fist { natural } else { &blow["total"] }, "target": blow["ac"],
        "dice": one(natural), "d20": natural, "effective_dc": blow["ac"],
        "bands": {
            "success": format!("The {named} connects.{hurt}"),
            "fail": format!("The {named} misses."),
        },
        "note": note, "hit": hit, "damage": blow["damage"],
    })
}

fn from_use(result: &Value, family: &str) -> Value {
    let dealt = whole(&result["damage"]);
    let hurt = landed(dealt != 0);
    let named = or(&result["result"], hurt);
    let named = if named == "done" { hurt.into() } else { named };
    let named = if matches!(named.as_str(), "success" | "fail" | "partial") {
        named
    } else {
        hurt.into()
    };
    let label = or(&result["ability"], "Play");
    let item = first(result, &["item_name", "item"], "");
    let faces = rows(&result["damage_dice"]);
    let face = faces.first().cloned().unwrap_or_default();
    json!({
        "family": family, "mode": if face.is_null() { "d20" } else { "d6" },
        "action": if item.is_empty() { label } else { format!("{item}.{label}") },
        "outcome": named, "natural": face,
        "total": (dealt != 0).then_some(dealt), "target": null, "dice": faces, "d20": face,
        "bands": {
            "success": if dealt != 0 { format!("Lands for {dealt} damage.") }
                       else { "The play lands.".into() },
            "fail": "No damage.", "partial": "A glancing blow.",
        },
        "note": if dealt != 0 { format!("{dealt} damage") } else { String::new() },
        "damage": dealt, "die_sides": (!face.is_null()).then_some(6),
    })
}

/// The reactions this pool can still pay for, and what each costs.
fn payable(pending: &Value, pool: &Value) -> Vec<String> {
    let used = ids(&pending["used"]);
    rows(&pending["reactions"])
        .iter()
        .filter(|row| row.is_object())
        .filter(|row| {
            let id = raw_text(&row["id"]);
            let cost = fields(&row["cost"]);
            (id.is_empty() || !has(&used, &id))
                && cost
                    .iter()
                    .all(|(dice, need)| whole(&pool[dice.as_str()]) >= whole(need))
        })
        .map(|row| {
            let cost: Vec<String> = fields(&row["cost"])
                .iter()
                .filter(|(_, need)| whole(need) > 0)
                .map(|(dice, need)| format!("{dice} {}", whole(need)))
                .collect();
            format!(
                "{} · {}",
                first(row, &["name", "id"], "React"),
                either(cost.join(", "), "Free")
            )
        })
        .collect()
}

fn foe_die(blow: &Value) -> (String, bool) {
    let tier = text(&blow["tier"]).to_lowercase();
    let boss = tier == "boss" || raw_text(&blow["die"]).to_lowercase() == "boss";
    (tier, boss)
}

/// What a foe's blow shows, whether it is on its way or has landed.
fn foe_blow(blow: &Value, family: &str) -> Value {
    let who = or(&blow["attacker_name"], "Enemy");
    let named = text(&blow["attack_name"]);
    let to_hit = whole(&blow["to_hit"]);
    let (tier, boss) = foe_die(blow);
    let or_null = |key: &str| {
        if truthy(&blow[key]) {
            blow[key].clone()
        } else {
            Value::Null
        }
    };
    let armour = blow.get("effective_ac").unwrap_or(&blow["ac"]);
    json!({
        "family": family, "mode": "d20",
        "action": if named.is_empty() { format!("{who} strikes") }
                  else { format!("{who} · {named}") },
        "natural": blow["d20"],
        "total": match whole(&blow["total"]) {
            0 => whole(&blow["d20"]) + to_hit,
            total => total,
        },
        "target": armour,
        "dice": if truthy(&blow["dice"]) { blow["dice"].clone() } else { one(&blow["d20"]) },
        "d20": blow["d20"], "proficiency": to_hit, "effective_dc": armour, "enemy": true,
        "tier": some(tier), "die": if boss { "boss" } else { "enemy" },
        "die_label": or(&blow["die_label"], if boss { "Boss Die" } else { "Enemy Die" }),
        "attack_id": or_null("attack_id"), "attack_name": some(named),
        "attack_line": or_null("attack_line"), "attack_choice": or_null("attack_choice"),
    })
}

/// A foe's blow while the player may still answer it.
pub(crate) fn incoming(pending: &Value, family: &str, pool: &Value) -> Value {
    if !pending.is_object() || pending["d20"].is_null() {
        return Value::Null;
    }
    let mut out = foe_blow(pending, &either(family.into(), "dicebound"));
    let answered = truthy(&pending["defence"]);
    let offered = payable(pending, pool);
    let would = match offered.as_slice() {
        _ if answered => "Still hits — spend more or take it.".into(),
        [] => "Would hit — take the blow.".into(),
        [only] => format!("Would hit — {only}, or take the blow."),
        [most @ .., last] => format!(
            "Would hit — {}, or {last}, or take the blow.",
            most.join(", ")
        ),
    };
    let faces = rows(&out["dice"]);
    let rolled = if faces.len() > 1 {
        let shown: Vec<String> = faces.iter().map(printed).collect();
        shown.join(" · ")
    } else {
        printed(&pending["d20"])
    };
    let mut note = format!("d20 {rolled}");
    let to_hit = whole(&pending["to_hit"]);
    if to_hit != 0 {
        note += &format!(" {to_hit:+}");
    }
    note += &format!(" vs AC {}", printed(&out["target"]));
    if !pending["table_total"].is_null() && faces.len() > 1 {
        note += &format!(" · table {}", printed(&pending["table_total"]));
    }
    let pick = &pending["attack_choice"];
    if !pick["face"].is_null() {
        note += &format!(
            " · {} {} → {}",
            printed(&pick["die"]),
            printed(&pick["face"]),
            first(pick, &["attack_name", "attack_id"], "None")
        );
    }
    out["outcome"] = json!(landed(truthy(&pending["would_hit"])));
    out["bands"] = json!({
        "success": would,
        "fail": if answered { "You slip it." }
                else { "Would miss — you can still take it, or let it go." },
    });
    out["note"] = json!(note);
    out["incoming"] = json!(true);
    out
}

/// The same blow once it has landed or missed. Its die does not tumble again.
fn foe_landed(blow: &Value, family: &str) -> Value {
    if blow["d20"].is_null() {
        return Value::Null;
    }
    let mut out = foe_blow(blow, family);
    let hit = truthy(&blow["hit"]);
    let dealt = whole(&blow["damage"]);
    let line = text(&blow["attack_line"]);
    let hurt = if dealt != 0 {
        format!("Hits for {dealt} damage.")
    } else {
        "Hits.".into()
    };
    out["attack_line"] = some(line.clone());
    out["outcome"] = json!(landed(hit));
    out["bands"] = json!({
        "success": if hit && !line.is_empty() { format!("{line} {hurt}") } else { hurt },
        "fail": "Misses.",
    });
    out["note"] = json!(match (hit, dealt) {
        (true, 0) => "hit".into(),
        (true, _) => format!("{dealt} damage"),
        _ => "miss".into(),
    });
    out["hit"] = json!(hit);
    out["damage"] = json!(dealt);
    out["kind"] = json!("enemy_attack");
    out["tumble"] = json!(false);
    out
}

/// The player's own die when they block, dodge or take cover.
fn reacted(result: &Value, family: &str) -> Value {
    let roll = if result["counter"].is_object() {
        &result["counter"]
    } else {
        result
    };
    let natural = &roll["d20"];
    if natural.is_null() {
        return Value::Null;
    }
    let success = truthy(&roll["success"]);
    let name = if truthy(&roll["name"]) {
        printed(&roll["name"])
    } else {
        or(&result["reaction"], "React")
    };
    let note = or(&roll["note"], "");
    let lands = or(
        &roll["text"],
        &format!("You failed to {} — the blow lands.", name.to_lowercase()),
    );
    let slips = format!("{name} holds. You slip the blow.");
    let (held, lost) = match (success, truthy(&roll["slipped"])) {
        (true, true) => (either(note.clone(), slips), lands),
        (true, false) => (either(note.clone(), format!("{name} holds.")), lands),
        _ => (slips, either(note.clone(), lands)),
    };
    json!({
        "family": family, "mode": "d20", "action": name, "outcome": landed(success),
        "natural": natural, "total": roll["total"], "target": roll["dc"],
        "dice": if truthy(&roll["dice"]) { roll["dice"].clone() } else { one(natural) },
        "d20": natural, "proficiency": whole(&roll["proficiency"]),
        "excess": whole(&roll["excess"]), "effective_dc": roll["dc"],
        "bands": {"success": held, "fail": lost}, "note": note, "die": "player",
        "die_label": or(&roll["die_label"], "Action Die"), "kind": "react",
    })
}

/// How the desk shows this result, or null when no dice need showing.
pub(crate) fn shown(result: &Value, family: &str) -> Value {
    let gate = &result["gate"];
    let with_dice = either(family.into(), "dicebound");
    let with_sheet = either(family.into(), "ember");
    match result["kind"].as_str().unwrap_or_default() {
        _ if truthy(gate) => from_gate(gate, &with_dice),
        "react" => reacted(result, &with_dice),
        "attack" if truthy(&result["result"]) => {
            struck(&result["result"], "Attack", &with_sheet, false)
        }
        "strike" if !result["d20"].is_null() => struck(result, "Bare fist", &with_dice, true),
        "use_ability" | "improvise" => from_use(result, &with_dice),
        "enemy_attack" => foe_landed(result, &with_dice),
        "check" => from_check(result, family),
        "quorum_move" => super::debate::shown(result, d6),
        _ => Value::Null,
    }
}

/// The same thing in the older shape, where a single face always lands.
pub(crate) fn as_gate(theater: &Value) -> Value {
    let mut gate = theater.clone();
    for (old, new) in [("d20", "natural"), ("effective_dc", "target")] {
        if gate[old].is_null() && !gate[new].is_null() {
            gate[old] = gate[new].clone();
        }
    }
    gate
}
