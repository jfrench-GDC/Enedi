//! Import the procedure section only. Never overwrite an original profile.
//!
//! A written blank profile may contain numeric checks, named dice, player
//! choices, conditional effects, costs, availability guards, helper calls and
//! Book links. A single die read as a sum may be followed by a separate
//! addition and a separate comparison. A step may grant one declared fact.
//! A step may raise one pip on a declared die face. A branch cannot.
//! An adjust may set a personal resource from a settings value (or a literal)
//! instead of adding a fixed amount. An availability guard may require every
//! listed condition. Anything else is refused. The live runner is not modified
//! and still rolls `sides`.
use crate::{compile, model::*};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn keys(v: &Value, allowed: &[&str], path: &str) -> Result<(), String> {
    for key in v
        .as_object()
        .ok_or_else(|| format!("{path}: expected object"))?
        .keys()
    {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("{path}/{key}: unsupported field"));
        }
    }
    Ok(())
}

pub(crate) fn atom(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn optional_rows<'a>(body: &'a Value, key: &str) -> Result<Option<&'a Vec<Value>>, String> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(rows)) => Ok(Some(rows)),
        Some(_) => Err(format!("Expected an array at /procedures/{key}")),
    }
}

fn ident<'a>(v: &'a Value, path: &str) -> Result<&'a str, String> {
    let id = v
        .as_str()
        .ok_or_else(|| format!("{path}: expected a name"))?;
    if !atom(id) {
        return Err(format!("{path}: expected a short name"));
    }
    Ok(id)
}

fn whole(v: &Value, path: &str) -> Result<i64, String> {
    v.as_i64()
        .ok_or_else(|| format!("{path}: expected an integer"))
}

fn face_value(v: &Value, path: &str) -> Result<FaceValue, String> {
    if v == "blank" {
        return Ok(FaceValue::Blank);
    }
    let obj = v
        .as_object()
        .ok_or_else(|| format!("{path}: expected a number, a symbol or blank"))?;
    let keys: Vec<_> = obj.keys().map(String::as_str).collect();
    if keys == ["number"] {
        return Ok(FaceValue::Number(whole(
            &obj["number"],
            &format!("{path}/number"),
        )?));
    }
    if keys == ["symbol"] {
        let symbol = obj["symbol"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("{path}/symbol: expected text"))?;
        return Ok(FaceValue::Symbol(symbol.into()));
    }
    if keys == ["pips"] {
        let rows = obj["pips"]
            .as_object()
            .ok_or_else(|| format!("{path}/pips: expected named pip counts"))?;
        let mut pips = crate::symbol_dice::Pips::new();
        for (name, value) in rows {
            if !atom(name) {
                return Err(format!("{path}/pips: unknown attribute {name}"));
            }
            let count = whole(value, &format!("{path}/pips/{name}"))?;
            if count <= 0 {
                return Err(format!("{path}/pips/{name}: expected positive pips"));
            }
            pips.insert(name.clone(), count);
        }
        crate::symbol_dice::checked_total(&pips).map_err(|why| format!("{path}/pips: {why}"))?;
        return Ok(crate::symbol_dice::face_value(&pips));
    }
    Err(format!(
        "{path}: expected a number, a symbol, pips, or blank"
    ))
}

fn faces(v: &Value, path: &str) -> Result<Vec<Face>, String> {
    let rows = v
        .as_array()
        .filter(|rows| !rows.is_empty())
        .ok_or_else(|| format!("{path}: expected at least one face"))?;
    rows.iter()
        .enumerate()
        .map(|(i, face)| {
            let at = format!("{path}/{i}");
            keys(face, &["value", "weight"], &at)?;
            let weight = u32::try_from(whole(&face["weight"], &format!("{at}/weight"))?)
                .map_err(|_| format!("{at}/weight: expected a positive weight"))?;
            if weight == 0 {
                return Err(format!("{at}/weight: expected a positive weight"));
            }
            Ok(Face {
                value: face_value(&face["value"], &format!("{at}/value"))?,
                weight,
            })
        })
        .collect()
}

struct Owned {
    resources: BTreeMap<String, bool>,
    tracks: BTreeMap<String, bool>,
    conditions: BTreeMap<String, u32>,
    dice: BTreeMap<String, String>,
    face_caps: BTreeMap<String, u32>,
}

fn balance_key(owned: &Owned, kind: &str, id: &str) -> Option<String> {
    let bag = if kind == "resource" {
        &owned.resources
    } else {
        &owned.tracks
    };
    for owner in ["actor", "table"] {
        let key = format!("{owner}.{kind}.{id}");
        if bag.contains_key(&key) {
            return Some(key);
        }
    }
    None
}

/// Resolve a declared balance. A missing name stays an actor reference so
/// compile can report INVALID_REFERENCE instead of failing the import.
fn account_key(owned: &Owned, kind: &str, id: &str) -> String {
    balance_key(owned, kind, id).unwrap_or_else(|| format!("actor.{kind}.{id}"))
}

pub(crate) fn sheet_binding(sheet: &Value, path: &str) -> Result<SheetBinding, String> {
    let map = sheet
        .as_object()
        .ok_or_else(|| format!("{path}: sheet needs one binding"))?;
    if map.len() != 1 {
        return Err(format!("{path}: sheet needs one binding"));
    }
    let (kind, value) = map.iter().next().unwrap();
    match kind.as_str() {
        "field" | "track" | "skill" | "action" | "investigative" | "modifier" | "stat"
        | "attribute" | "entry" => {
            let name = value
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| format!("{path}: sheet needs a named field"))?;
            Ok(SheetBinding {
                source: kind.clone(),
                field: name.into(),
            })
        }
        "fate_points" | "stress" | "retrieve_bonus" | "hp" | "max_hp" | "surges" | "hit_dice" => {
            if value != &Value::Bool(true) {
                return Err(format!("{path}: sheet flag must be true"));
            }
            Ok(SheetBinding {
                source: "scalar".into(),
                field: kind.clone(),
            })
        }
        _ => Err(format!("{path}: unknown sheet binding")),
    }
}

fn balance(
    row: &Value,
    path: &str,
    kind: &str,
    doc: &mut Ruleset,
    owned: &mut Owned,
) -> Result<(), String> {
    let allowed: &[&str] = if kind == "resource" {
        &[
            "id",
            "label",
            "min",
            "max",
            "initial",
            "owner",
            "sheet",
            "other_write",
            "type",
            "visibility",
            "missing",
            "read",
            "aside",
            "each",
            "out_at",
        ]
    } else {
        &[
            "id",
            "label",
            "min",
            "max",
            "initial",
            "type",
            "visibility",
            "owner",
            "other_write",
        ]
    };
    keys(row, allowed, path)?;
    let id = ident(&row["id"], &format!("{path}/id"))?;
    if row.get("type").is_some_and(|value| value != "number") {
        return Err(format!("{path}/type: expected a number"));
    }
    let shared = kind == "resource" && row.get("owner").is_some_and(|owner| owner == "shared");
    if let Some(owner) = row.get("owner") {
        if owner != "personal" && owner != "shared" {
            return Err(format!("{path}/owner: choose each character or the table"));
        }
        if owner == "shared" && kind != "resource" {
            return Err(format!("{path}/owner: a track belongs to the table"));
        }
    }
    if shared && row.get("sheet").is_some() {
        return Err(format!(
            "{path}/sheet: a sheet binding belongs to each character"
        ));
    }
    if shared && !doc.rules.owners.iter().any(|owner| owner.id == "table") {
        doc.rules.owners.push(Owner {
            id: "table".into(),
            scope: Scope::Global,
        });
    }
    let sheet = row
        .get("sheet")
        .map(|value| sheet_binding(value, &format!("{path}/sheet")))
        .transpose()?;
    let min = whole(&row["min"], &format!("{path}/min"))?;
    let max = whole(&row["max"], &format!("{path}/max"))?;
    let initial = whole(&row["initial"], &format!("{path}/initial"))?;
    let bag = if kind == "resource" {
        &mut owned.resources
    } else {
        &mut owned.tracks
    };
    let other_write = row
        .get("other_write")
        .map(|v| {
            v.as_bool()
                .ok_or_else(|| format!("{path}/other_write: expected true or false"))
        })
        .transpose()?;
    if other_write == Some(true) && row["owner"] != "personal" {
        return Err(format!(
            "{path}/owner: declare personal ownership before granting access"
        ));
    }
    let visibility = match row.get("visibility").and_then(Value::as_str) {
        None => None,
        Some("public") => Some(Visibility::Public),
        Some("owner") => Some(Visibility::Owner),
        Some("gm") => Some(Visibility::Gm),
        Some(_) => {
            return Err(format!(
                "{path}/visibility: choose everyone, this character, or the GM"
            ))
        }
    };
    let missing = match row.get("missing").and_then(Value::as_str) {
        None => None,
        Some("optional") => Some(MissingPolicy::Optional),
        Some("required") => Some(MissingPolicy::Required),
        Some(_) => {
            return Err(format!(
                "{path}/missing: keep the starting value or require the sheet"
            ))
        }
    };
    let read = match row.get("read").and_then(Value::as_str) {
        None => None,
        Some("seed") => Some(ReadWhen::Seed),
        Some("execution") => Some(ReadWhen::Execution),
        Some("linked") => Some(ReadWhen::Linked),
        Some(_) => {
            return Err(format!(
            "{path}/read: seed once, read the sheet at execution, or keep the number on the sheet"
        ))
        }
    };
    if (missing.is_some() || read.is_some()) && sheet.is_none() {
        return Err(format!(
            "{path}/sheet: choose a sheet source before setting how it is read"
        ));
    }
    if read == Some(ReadWhen::Linked)
        && sheet
            .as_ref()
            .is_some_and(|binding| !crate::sheet::writable(binding))
    {
        return Err(format!("{path}/read: {}", crate::sheet::NOT_WRITABLE));
    }
    let aside = match row.get("aside") {
        None => None,
        Some(Value::Bool(aside)) => Some(*aside),
        Some(_) => return Err(format!("{path}/aside: expected true or false")),
    };
    let each = match row.get("each") {
        None => None,
        Some(Value::Bool(each)) => Some(*each),
        Some(_) => return Err(format!("{path}/each: expected true or false")),
    };
    if each == Some(true) && sheet.as_ref().is_some_and(|from| from.source != "entry") {
        return Err(format!(
            "{path}/sheet: choose the part of the sheet that holds these numbers"
        ));
    }
    let out_at = (row.get("out_at"))
        .map(|at| whole(at, &format!("{path}/out_at")))
        .transpose()?;
    let owner = if shared { "table" } else { "actor" };
    let key = format!("{owner}.{kind}.{id}");
    if bag.insert(key.clone(), other_write == Some(true)).is_some() {
        return Err(format!("{path}/id: duplicate {kind}"));
    }
    let row_balance = Balance {
        other_write: if shared { None } else { other_write },
        per_character: (kind == "track" && row["owner"] == "personal").then_some(true),
        sheet,
        visibility,
        missing,
        read,
        aside,
        each,
        out_at,
        owner: owner.into(),
        id: id.into(),
        min,
        max,
        initial,
    };
    if kind == "resource" {
        doc.rules.resources.push(row_balance);
    } else {
        doc.rules.tracks.push(row_balance);
    }
    if let Some(label) = row["label"].as_str() {
        doc.presentation.labels.insert(key, label.into());
    }
    Ok(())
}

fn effect_one(step: &Value, at: &str, owned: &Owned) -> Result<Option<Effect>, String> {
    let op = step["op"].as_str().unwrap_or("");
    if op == "commit" {
        keys(step, &["op"], at)?;
        return Ok(None);
    }
    if op == "adjust" || op == "advance" {
        let (field, kind) = if op == "adjust" {
            ("resource", "resource")
        } else {
            ("track", "track")
        };
        let id = ident(&step[field], &format!("{at}/{field}"))?;
        let key = balance_key(owned, kind, id)
            .ok_or_else(|| format!("{at}/{field}: missing {kind} {id}"))?;
        if let Some(target) = step.get("target") {
            keys(step, &["op", field, "amount", "target"], at)?;
            let accounts = if kind == "resource" {
                &owned.resources
            } else {
                &owned.tracks
            };
            if target != "other" || accounts.get(&key) != Some(&true) {
                return Err(format!(
                    "{at}/target: select another actor only for a permitted personal {kind}"
                ));
            }
            keys(&step["amount"], &["lit"], &format!("{at}/amount"))?;
            return Ok(Some(Effect::AdjustOther {
                account: key,
                delta: whole(&step["amount"]["lit"], &format!("{at}/amount/lit"))?,
            }));
        }
        if step.get("set").is_some() {
            if op != "adjust" {
                return Err(format!("{at}/set: only an adjust may set a balance"));
            }
            if step.get("amount").is_some() {
                return Err(format!("{at}: use set or amount, not both"));
            }
            keys(step, &["op", field, "set"], at)?;
            return Ok(Some(Effect::Assign {
                account: key,
                value: amount_of(&step["set"], &format!("{at}/set"), owned)?,
            }));
        }
        keys(step, &["op", field, "amount"], at)?;
        keys(&step["amount"], &["lit"], &format!("{at}/amount"))?;
        return Ok(Some(Effect::Adjust {
            account: key,
            delta: Amount::Literal(whole(&step["amount"]["lit"], &format!("{at}/amount/lit"))?),
        }));
    }
    if op == "condition" {
        keys(step, &["op", "id", "target", "duration"], at)?;
        if step["target"] != "self" {
            return Err(format!("{at}/target: expected the acting character"));
        }
        keys(&step["duration"], &["turns"], &format!("{at}/duration"))?;
        let turns = u32::try_from(whole(
            &step["duration"]["turns"],
            &format!("{at}/duration/turns"),
        )?)
        .map_err(|_| format!("{at}/duration/turns: expected a positive duration"))?;
        if turns == 0 {
            return Err(format!("{at}/duration/turns: expected a positive duration"));
        }
        let id = ident(&step["id"], &format!("{at}/id"))?;
        let key = format!("actor.condition.{id}");
        match owned.conditions.get(&key).copied() {
            Some(declared) if declared == turns => {}
            Some(_) => {
                return Err(format!("{at}/duration/turns: does not match the condition"));
            }
            None => return Err(format!("{at}/id: missing condition {id}")),
        }
        return Ok(Some(Effect::Apply { condition: key }));
    }
    if op == "call" {
        return helper_call(step, at).map(Some);
    }
    // A grant stays a step of its own. A branch, and a choice answer, cannot write a fact.
    Err(format!("{at}: unsupported effect"))
}

fn grant_fact(step: &Value, at: &str, doc: &Ruleset) -> Result<Effect, String> {
    keys(step, &["op", "event", "for", "payload"], at)?;
    if step["for"] != "scenario" || step["event"] != "learn" {
        return Err(format!("{at}: unsupported effect"));
    }
    keys(&step["payload"], &["fact"], &format!("{at}/payload"))?;
    let id = ident(&step["payload"]["fact"], &format!("{at}/payload/fact"))?;
    if !doc
        .rules
        .facts
        .iter()
        .any(|fact| fact.owner == "actor" && fact.id == id)
    {
        return Err(format!("{at}/payload/fact: missing fact {id}"));
    }
    Ok(Effect::Grant {
        fact: format!("actor.fact.{id}"),
    })
}

fn move_card(step: &Value, at: &str, doc: &Ruleset) -> Result<Effect, String> {
    keys(step, &["op", "card", "from", "to"], at)?;
    let card = ident(&step["card"], &format!("{at}/card"))?;
    let from = ident(&step["from"], &format!("{at}/from"))?;
    let to = ident(&step["to"], &format!("{at}/to"))?;
    for (name, label) in [(from, "from"), (to, "to")] {
        if !doc
            .rules
            .zones
            .iter()
            .any(|zone| zone.owner == "actor" && zone.id == name)
        {
            return Err(format!("{at}/{label}: missing zone {name}"));
        }
    }
    let placed = doc
        .rules
        .zones
        .iter()
        .any(|zone| zone.cards.iter().any(|item| item == card));
    if !placed {
        return Err(format!("{at}/card: missing card {card}"));
    }
    Ok(Effect::Move {
        card: card.into(),
        from: format!("actor.zone.{from}"),
        to: format!("actor.zone.{to}"),
    })
}

fn open_pool(step: &Value, at: &str, doc: &Ruleset) -> Result<Effect, String> {
    keys(step, &["op"], at)?;
    let dice: Vec<_> = doc
        .rules
        .dice
        .iter()
        .filter(|die| die.owner == "actor")
        .collect();
    if dice.is_empty() {
        return Err(format!("{at}: no such die"));
    }
    let width = dice[0].faces.len();
    if width < 2 || dice.iter().any(|die| die.faces.len() != width) {
        return Err(format!("{at}: dice must share a face count"));
    }
    Ok(Effect::Pool)
}

fn react_to(step: &Value, at: &str, doc: &Ruleset) -> Result<Effect, String> {
    keys(
        step,
        &["op", "blow", "attribute", "cost", "defence", "die"],
        at,
    )?;
    let blow = ident(&step["blow"], &format!("{at}/blow"))?;
    let attribute = ident(&step["attribute"], &format!("{at}/attribute"))?;
    let cost = whole(&step["cost"], &format!("{at}/cost"))?;
    if cost < 1 {
        return Err(format!("{at}/cost: a cost is a positive amount"));
    }
    let defence = whole(&step["defence"], &format!("{at}/defence"))?;
    if defence < 1 {
        return Err(format!("{at}/defence: expected a positive defence"));
    }
    let selected = step
        .get("die")
        .map(|v| ident(v, &format!("{at}/die")))
        .transpose()?;
    let dice: Vec<_> = doc
        .rules
        .dice
        .iter()
        .filter(|die| die.owner == "actor" && selected.is_none_or(|id| die.id == id))
        .collect();
    if dice.is_empty() {
        return Err(format!("{at}/die: no such die"));
    }
    let width = dice[0].faces.len();
    if !(2..=1000).contains(&width) || dice.iter().any(|die| die.faces.len() != width) {
        return Err(format!("{at}/die: select a die with 2 to 1000 faces"));
    }
    Ok(Effect::React {
        die: selected.map(|id| format!("actor.die.{id}")),
        blow: blow.into(),
        attribute: attribute.into(),
        cost: u32::try_from(cost).map_err(|_| format!("{at}/cost: a cost is a positive amount"))?,
        defence: u32::try_from(defence)
            .map_err(|_| format!("{at}/defence: expected a positive defence"))?,
    })
}

fn strike(step: &Value, at: &str) -> Result<Effect, String> {
    keys(
        step,
        &[
            "op",
            "attribute",
            "damage",
            "ac",
            "cost",
            "sides",
            "auto_hit",
            "auto_miss",
        ],
        at,
    )?;
    let attribute = ident(&step["attribute"], &format!("{at}/attribute"))?;
    let damage = u32::try_from(whole(&step["damage"], &format!("{at}/damage"))?)
        .map_err(|_| format!("{at}/damage: expected a positive wound"))?;
    if damage == 0 {
        return Err(format!("{at}/damage: expected a positive wound"));
    }
    let ac = u32::try_from(whole(&step["ac"], &format!("{at}/ac"))?)
        .map_err(|_| format!("{at}/ac: expected armour"))?;
    if ac == 0 {
        return Err(format!("{at}/ac: expected armour"));
    }
    let check = PaidRoll::from_step(step).map_err(|reason| format!("{at}/{reason}"))?;
    Ok(Effect::Strike {
        check,
        attribute: attribute.into(),
        damage,
        ac,
    })
}

fn raise_face(step: &Value, at: &str, doc: &Ruleset, owned: &Owned) -> Result<Effect, String> {
    keys(step, &["op", "die", "index", "attribute", "resource"], at)?;
    let id = ident(&step["die"], &format!("{at}/die"))?;
    let key = format!("actor.die.{id}");
    let die = doc
        .rules
        .dice
        .iter()
        .find(|die| die.owner == "actor" && die.id == id)
        .ok_or_else(|| format!("{at}/die: no such die"))?;
    let index = u32::try_from(whole(&step["index"], &format!("{at}/index"))?)
        .map_err(|_| format!("{at}/index: no such face"))?;
    if index as usize >= die.faces.len() {
        return Err(format!("{at}/index: no such face"));
    }
    let attribute = ident(&step["attribute"], &format!("{at}/attribute"))?;
    let resource = ident(&step["resource"], &format!("{at}/resource"))?;
    let account = balance_key(owned, "resource", resource)
        .ok_or_else(|| format!("{at}/resource: missing resource {resource}"))?;
    let cap = owned
        .face_caps
        .get(&key)
        .copied()
        .ok_or_else(|| format!("{at}/die: no such die"))?;
    Ok(Effect::Face {
        die: key,
        index,
        attribute: attribute.into(),
        cap,
        account,
    })
}

fn pip_face(value: &Value, path: &str, cap: u32) -> Result<Face, String> {
    let face = value
        .as_object()
        .ok_or_else(|| format!("{path}: expected a face"))?;
    if face.is_empty() {
        return Ok(Face {
            value: FaceValue::Blank,
            weight: 1,
        });
    }
    let mut pips = crate::symbol_dice::Pips::new();
    for (name, value) in face {
        if !atom(name) {
            return Err(format!("{path}: unknown attribute {name}"));
        }
        let count = whole(value, &format!("{path}/{name}"))?;
        if count <= 0 {
            return Err(format!("{path}/{name}: expected positive pips"));
        }
        pips.insert(name.clone(), count);
    }
    let total = crate::symbol_dice::checked_total(&pips).map_err(|why| format!("{path}: {why}"))?;
    if total > i64::from(cap) {
        return Err(format!("{path}: a face may hold at most {cap} points"));
    }
    Ok(Face {
        value: crate::symbol_dice::face_value(&pips),
        weight: 1,
    })
}

fn import_dice(body: &Value, draft: &mut Ruleset, owned: &mut Owned) -> Result<(), String> {
    let Some(rows) = optional_rows(body, "dice")? else {
        return Ok(());
    };
    for (index, row) in rows.iter().enumerate() {
        let path = format!("/procedures/dice/{index}");
        keys(row, &["id", "cap", "faces"], &path)?;
        let id = ident(&row["id"], &format!("{path}/id"))?;
        let key = format!("actor.die.{id}");
        if owned.dice.contains_key(&key) {
            return Err(format!("{path}/id: duplicate die"));
        }
        let cap = u32::try_from(whole(&row["cap"], &format!("{path}/cap"))?)
            .map_err(|_| format!("{path}/cap: expected a positive cap"))?;
        if cap == 0 {
            return Err(format!("{path}/cap: expected a positive cap"));
        }
        let faces = row["faces"]
            .as_array()
            .filter(|faces| !faces.is_empty())
            .ok_or_else(|| format!("{path}/faces: expected at least one face"))?;
        let mut typed = Vec::new();
        for (face_index, face) in faces.iter().enumerate() {
            typed.push(pip_face(face, &format!("{path}/faces/{face_index}"), cap)?);
        }
        draft.rules.dice.push(Die {
            owner: "actor".into(),
            id: id.into(),
            faces: typed,
        });
        owned.dice.insert(key.clone(), format!("{path}/faces"));
        owned.face_caps.insert(key, cap);
    }
    Ok(())
}

fn import_zones(body: &Value, draft: &mut Ruleset) -> Result<(), String> {
    let Some(rows) = optional_rows(body, "zones")? else {
        return Ok(());
    };
    for (index, row) in rows.iter().enumerate() {
        let path = format!("/procedures/zones/{index}");
        keys(
            row,
            &[
                "id",
                "initial",
                "owner",
                "visibility",
                "opposed_icons",
                "starts",
            ],
            &path,
        )?;
        let id = ident(&row["id"], &format!("{path}/id"))?;
        if draft.rules.zones.iter().any(|zone| zone.id == id) {
            return Err(format!("{path}/id: duplicate zone"));
        }
        if let Some(owner) = row.get("owner").and_then(Value::as_str) {
            if owner != "personal" && !atom(owner) {
                return Err(format!("{path}/owner: expected a short name"));
            }
        }
        let visibility = match row
            .get("visibility")
            .and_then(Value::as_str)
            .unwrap_or("owner")
        {
            "owner" => Visibility::Owner,
            "public" => Visibility::Public,
            "gm" => Visibility::Gm,
            _ => return Err(format!("{path}/visibility: expected owner, public, or gm")),
        };
        let initial = row["initial"]
            .as_array()
            .ok_or_else(|| format!("{path}/initial: expected cards"))?;
        let mut cards = Vec::new();
        for (card_index, card) in initial.iter().enumerate() {
            let card_path = format!("{path}/initial/{card_index}");
            let name = if card.is_string() {
                ident(card, &card_path)?
            } else {
                keys(card, &["id"], &card_path)?;
                ident(&card["id"], &format!("{card_path}/id"))?
            };
            if cards.iter().any(|known| known == name) {
                // Copies play on the full document. The typed ruleset holds one of each.
                return Err(format!("{card_path}: unsupported field copies"));
            }
            cards.push(name.to_string());
        }
        let mut opening = cards.len();
        let mut starts = BTreeMap::new();
        if let Some(starts_row) = row.get("starts") {
            if let Some(map) = starts_row.as_object() {
                for held in map.values() {
                    if let Some(list) = held.as_array() {
                        for card in list {
                            let name = if card.is_string() {
                                card.as_str().unwrap_or("").to_string()
                            } else {
                                card.get("id")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_string()
                            };
                            if !name.is_empty() && !cards.iter().any(|known| known == &name) {
                                cards.push(name);
                            }
                        }
                    }
                }
            }
        }
        if let Some(starts_row) = row.get("starts") {
            if row["owner"] != "personal" {
                return Err(format!(
                    "{path}/starts: choose starting cards for each actor on a personal pile"
                ));
            }
            let map = starts_row
                .as_object()
                .ok_or_else(|| format!("{path}/starts: expected cards for each actor"))?;
            for (actor, held) in map {
                if !atom(actor) {
                    return Err(format!("{path}/starts: expected a short name"));
                }
                let list = held
                    .as_array()
                    .ok_or_else(|| format!("{path}/starts/{actor}: expected cards"))?;
                opening = opening.max(list.len());
                let mut seen = Vec::new();
                for (card_index, card) in list.iter().enumerate() {
                    let card_path = format!("{path}/starts/{actor}/{card_index}");
                    let name = if card.is_string() {
                        ident(card, &card_path)?
                    } else {
                        keys(card, &["id"], &card_path)?;
                        ident(&card["id"], &format!("{card_path}/id"))?
                    };
                    if seen.iter().any(|known| known == name) {
                        // Copies play on the full document. The typed ruleset holds one of each.
                        return Err(format!("{card_path}: unsupported field copies"));
                    }
                    seen.push(name.to_string());
                }
                starts.insert(actor.clone(), seen);
            }
        }
        let capacity =
            u32::try_from(opening.max(1)).map_err(|_| format!("{path}/initial: too many cards"))?;
        let mut opposed_icons = Vec::new();
        if let Some(icons) = row.get("opposed_icons") {
            if row["owner"] != "personal" || visibility != Visibility::Owner {
                return Err(format!(
                    "{path}/opposed_icons: select an owner-visible personal pile"
                ));
            }
            for (index, icon) in icons
                .as_array()
                .ok_or_else(|| format!("{path}/opposed_icons: select the allowed icons"))?
                .iter()
                .enumerate()
            {
                let id = ident(icon, &format!("{path}/opposed_icons/{index}"))?;
                if opposed_icons.iter().any(|known| known == id) {
                    return Err(format!("{path}/opposed_icons/{index}: duplicate icon"));
                }
                opposed_icons.push(id.to_string());
            }
        }
        draft.rules.zones.push(Zone {
            owner: "actor".into(),
            id: id.into(),
            visibility,
            capacity,
            cards,
            opposed_icons,
            starts,
        });
    }
    Ok(())
}

fn import_cards(body: &Value, draft: &mut Ruleset) -> Result<(), String> {
    let Some(rows) = optional_rows(body, "cards")? else {
        return Ok(());
    };
    for (index, row) in rows.iter().enumerate() {
        let path = format!("/procedures/cards/{index}");
        keys(
            row,
            &[
                "id", "label", "icons", "cites", "gap", "text", "plays", "of", "needs", "sides",
            ],
            &path,
        )?;
        let id = ident(&row["id"], &format!("{path}/id"))?;
        if draft
            .rules
            .cards
            .iter()
            .any(|card| card.owner == "actor" && card.id == id)
        {
            return Err(format!("{path}/id: duplicate card"));
        }
        let mut icons = BTreeMap::new();
        if let Some(row_icons) = row.get("icons") {
            let map = row_icons
                .as_object()
                .ok_or_else(|| format!("{path}/icons: expected icon counts"))?;
            for (icon, count) in map {
                if !atom(icon) {
                    return Err(format!("{path}/icons: expected a short name"));
                }
                icons.insert(icon.clone(), whole(count, &format!("{path}/icons/{icon}"))?);
            }
        }
        draft.rules.cards.push(crate::model::Card {
            owner: "actor".into(),
            id: id.into(),
            label: row
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or(id)
                .to_string(),
            icons,
        });
    }
    Ok(())
}

fn helper_call(step: &Value, at: &str) -> Result<Effect, String> {
    keys(
        step,
        &[
            "op",
            "procedure",
            "inputs",
            "max_depth",
            "as",
            "label",
            "source",
        ],
        at,
    )?;
    if step
        .get("inputs")
        .is_some_and(|v| !(v.is_null() || v == &json!({})))
    {
        return Err(format!("{at}/inputs: a helper call has no inputs"));
    }
    if let Some(depth) = step.get("max_depth").filter(|v| !v.is_null()) {
        let n = whole(depth, &format!("{at}/max_depth"))?;
        if !(1..=32).contains(&n) {
            return Err(format!("{at}/max_depth: expected a depth from 1 to 32"));
        }
    }
    let id = ident(&step["procedure"], &format!("{at}/procedure"))?;
    Ok(Effect::Call {
        procedure: format!("actor.procedure.{id}"),
    })
}

fn effects(rows: &Value, path: &str, owned: &Owned) -> Result<Vec<Effect>, String> {
    let rows = rows
        .as_array()
        .ok_or_else(|| format!("{path}: expected a list"))?;
    let mut out = Vec::new();
    for (i, step) in rows.iter().enumerate() {
        if let Some(effect) = effect_one(step, &format!("{path}/{i}"), owned)? {
            out.push(effect);
        }
    }
    Ok(out)
}

fn positive_cost(v: &Value, path: &str) -> Result<i64, String> {
    let n = if v.is_object() {
        keys(v, &["lit"], path)?;
        whole(&v["lit"], &format!("{path}/lit"))?
    } else {
        whole(v, path)?
    };
    if n < 1 {
        return Err(format!("{path}: a cost is a positive amount"));
    }
    Ok(n)
}

fn procedure_costs(row: &Value, at: &str, owned: &Owned) -> Result<Vec<Cost>, String> {
    let Some(raw) = row.get("cost").filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let rows = raw
        .as_array()
        .ok_or_else(|| format!("{at}/cost: expected a list"))?;
    let mut out = Vec::new();
    for (i, cost) in rows.iter().enumerate() {
        let path = format!("{at}/cost/{i}");
        keys(cost, &["resource", "amount"], &path)?;
        let id = ident(&cost["resource"], &format!("{path}/resource"))?;
        let amount = positive_cost(&cost["amount"], &format!("{path}/amount"))?;
        let account = account_key(owned, "resource", id);
        out.push(Cost {
            account,
            amount: Amount::Literal(amount),
        });
    }
    Ok(out)
}

fn amount_of(v: &Value, path: &str, owned: &Owned) -> Result<Amount, String> {
    if v.get("lit").is_some() {
        keys(v, &["lit", "type"], path)?;
        if v.get("type").is_some_and(|t| t != "number") {
            return Err(format!("{path}/type: expected a number"));
        }
        return Ok(Amount::Literal(whole(&v["lit"], &format!("{path}/lit"))?));
    }
    if let Some(name) = v.get("ref").and_then(Value::as_str) {
        keys(v, &["ref", "reading", "at"], path)?;
        if let Some(zone) = name.strip_prefix("aim.zone.") {
            if !atom(zone) {
                return Err(format!("{path}/ref: expected a short name"));
            }
            if v.get("reading").and_then(Value::as_str) != Some("icons") {
                return Err(format!("{path}/reading: an opposed pile reading is icons"));
            }
            let icon = v
                .get("at")
                .and_then(|node| {
                    node.get("lit")
                        .and_then(Value::as_str)
                        .or_else(|| node.as_str())
                })
                .filter(|icon| atom(icon))
                .ok_or_else(|| format!("{path}/at: name the opposed icon"))?;
            return Ok(Amount::pile(
                format!("aim.zone.{zone}"),
                "icons",
                Some(json!(icon)),
            ));
        }
        // A name with no kind is an earlier result of this procedure. The full
        // document runs that comparison; the narrow plan has no word for it.
        let (kind, id) = name
            .split_once('.')
            .ok_or_else(|| format!("{path}/ref: unsupported condition"))?;
        if !atom(id) {
            return Err(format!("{path}/ref: expected a short name"));
        }
        let key = match kind {
            "resource" => account_key(owned, "resource", id),
            "track" => account_key(owned, "track", id),
            "value" => format!("settings.value.{id}"),
            "zone" => format!("actor.zone.{id}"),
            "card" => format!("actor.card.{id}"),
            _ => return Err(format!("{path}/ref: unsupported condition")),
        };
        if matches!(kind, "zone" | "card") && v.get("reading").and_then(Value::as_str).is_none() {
            return Err(format!("{path}/reading: a pile reading is required"));
        }
        if matches!(kind, "zone" | "card")
            || v.get("reading").and_then(Value::as_str) == Some("matching")
        {
            let reading = v
                .get("reading")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{path}/reading: a pile reading is required"))?;
            let at = match v.get("at") {
                None | Some(Value::Null) => None,
                Some(node) if node.get("ref").and_then(Value::as_str).is_some() => {
                    Some(node.clone())
                }
                Some(node) => Some(Value::String(
                    node.get("lit")
                        .map(|lit| match lit {
                            Value::String(text) => text.clone(),
                            other => other.to_string(),
                        })
                        .or_else(|| node.as_str().map(str::to_string))
                        .ok_or_else(|| format!("{path}/at: expected the icon name"))?,
                )),
            };
            return Ok(Amount::pile(key, reading, at));
        }
        return Ok(Amount::read(key));
    }
    Err(format!("{path}: unsupported condition"))
}

fn opposed_read(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get("ref")
                .and_then(Value::as_str)
                .is_some_and(|name| name.starts_with("aim.zone."))
                || map.values().any(opposed_read)
        }
        Value::Array(rows) => rows.iter().any(opposed_read),
        _ => false,
    }
}

fn parse_guard(value: &Value, at: &str, owned: &Owned) -> Result<Guard, String> {
    if opposed_read(value) {
        return Err(format!(
            "{at}/available: an opposed pile is read when the action resolves"
        ));
    }
    parse_guard_at(value, &format!("{at}/available"), owned)
}

fn parse_guard_at(value: &Value, path: &str, owned: &Owned) -> Result<Guard, String> {
    if value.get("all").is_some() {
        keys(value, &["all"], path)?;
        let parts = value["all"]
            .as_array()
            .filter(|rows| !rows.is_empty())
            .ok_or_else(|| format!("{path}/all: expected a condition"))?;
        let mut guards = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            guards.push(parse_guard_at(part, &format!("{path}/all/{index}"), owned)?);
        }
        return Ok(Guard::All { of: guards });
    }
    if value.get("after").is_some() {
        keys(value, &["after"], path)?;
        let id = ident(&value["after"], &format!("{path}/after"))?;
        return Ok(Guard::After {
            procedure: format!("actor.procedure.{id}"),
        });
    }
    if value.get("fact").is_some() {
        keys(value, &["fact"], path)?;
        let id = ident(&value["fact"], &format!("{path}/fact"))?;
        return Ok(Guard::Fact {
            fact: format!("actor.fact.{id}"),
        });
    }
    if let Some(op) = value.get("calc").and_then(Value::as_str) {
        keys(value, &["calc", "of"], path)?;
        let rel = match op {
            "eq" => Rel::Eq,
            "gt" => Rel::Gt,
            "lt" => Rel::Lt,
            "gte" => Rel::Gte,
            "lte" => Rel::Lte,
            _ => return Err(format!("{path}/calc: unsupported condition")),
        };
        let args = value["of"]
            .as_array()
            .filter(|args| args.len() == 2)
            .ok_or_else(|| format!("{path}/of: expected two values"))?;
        return Ok(Guard::Compare {
            op: rel,
            left: amount_of(&args[0], &format!("{path}/of/0"), owned)?,
            right: amount_of(&args[1], &format!("{path}/of/1"), owned)?,
        });
    }
    Err(format!("{path}: unsupported condition"))
}

fn automation_of(row: &Value, at: &str) -> Result<Automation, String> {
    match row.get("automation_level") {
        None | Some(Value::Null) => Ok(Automation::Automated),
        Some(Value::String(level)) => match level.as_str() {
            "automated" | "Automated" => Ok(Automation::Automated),
            "assisted" | "Assisted" => Ok(Automation::Assisted),
            "adjudicated" | "Adjudicated" => Ok(Automation::Adjudicated),
            "manual" | "Manual" => Ok(Automation::Manual),
            _ => Err(format!(
                "{at}/automation_level: expected automated, assisted, adjudicated or manual"
            )),
        },
        Some(_) => Err(format!(
            "{at}/automation_level: expected automated, assisted, adjudicated or manual"
        )),
    }
}

fn import_book(source: &Value, presents: &Value, doc: &mut Ruleset) -> Result<(), String> {
    keys(
        presents,
        &["studio_book", "studio_omitted"],
        "/procedures/presents",
    )?;
    if let Some(omitted) = presents.get("studio_omitted").filter(|v| !v.is_null()) {
        let rows = omitted.as_array().ok_or_else(|| {
            "/procedures/presents/studio_omitted: expected a list of omitted sheet values"
                .to_string()
        })?;
        for (i, row) in rows.iter().enumerate() {
            let path = format!("/procedures/presents/studio_omitted/{i}");
            let Some(key) = row.as_str() else {
                return Err(format!("{path}: expected resources:name or tracks:name"));
            };
            let Some((kind, id)) = key.split_once(':') else {
                return Err(format!("{path}: expected resources:name or tracks:name"));
            };
            if kind != "resources" && kind != "tracks" {
                return Err(format!("{path}: expected resources:name or tracks:name"));
            }
            ident(&json!(id), &path)?;
        }
    }
    let Some(links) = presents.get("studio_book").filter(|v| !v.is_null()) else {
        return Ok(());
    };
    let links = links
        .as_object()
        .ok_or_else(|| "/procedures/presents/studio_book: expected an object".to_string())?;
    let book = source.get("book").filter(|v| v.is_object());
    for (proc_id, link) in links {
        let path = format!("/procedures/presents/studio_book/{proc_id}");
        if !atom(proc_id) {
            return Err(format!("{path}: expected a short name"));
        }
        keys(link, &["chapter", "entry"], &path)?;
        let chapter = ident(&link["chapter"], &format!("{path}/chapter"))?;
        let entry = ident(&link["entry"], &format!("{path}/entry"))?;
        let present = book
            .and_then(|rows| rows.get(chapter))
            .and_then(Value::as_array)
            .is_some_and(|rows| {
                rows.iter()
                    .any(|row| row.get("id").and_then(Value::as_str) == Some(entry))
            });
        if present
            && !doc
                .rules
                .book_entries
                .iter()
                .any(|known| known.chapter == chapter && known.id == entry)
        {
            doc.rules.book_entries.push(BookEntry {
                chapter: chapter.into(),
                id: entry.into(),
            });
        }
        doc.rules.book_links.push(BookLink {
            procedure: format!("actor.procedure.{proc_id}"),
            chapter: chapter.into(),
            entry: entry.into(),
        });
    }
    Ok(())
}

#[derive(Clone)]
struct OptionDraft {
    id: String,
    label: String,
    value: Option<bool>,
    effects: Vec<Effect>,
}

enum Piece {
    Check {
        die: String,
        again: Option<i64>,
        against: Amount,
        capture: String,
        output: String,
    },
    Choice {
        name: String,
        prompt: String,
        options: Vec<OptionDraft>,
        participants: Vec<String>,
    },
    Branch {
        gate: String,
        then: Vec<Effect>,
        fail: Vec<Effect>,
    },
    Always(Vec<Effect>),
    Sum {
        die: String,
        capture: String,
    },
    Add {
        capture: String,
        right: Amount,
        output: String,
    },
    Margin {
        left: String,
        right: Amount,
        capture: String,
    },
    Pass {
        margin: String,
        output: String,
    },
    Remember {
        amount: Amount,
        output: String,
    },
    Window {
        kind: Window,
        procedure: String,
        optional: bool,
    },
    Diff {
        name: String,
        left: Amount,
        right: Amount,
    },
    Hold {
        name: String,
        kind: String,
        value: Value,
    },
    WhenCalc {
        when: Value,
        then: Vec<Effect>,
        fail: Vec<Effect>,
    },
}

fn reads_capture(value: &Value, capture: &str) -> bool {
    match value {
        Value::Object(map) => {
            map.get("read").and_then(Value::as_str) == Some(capture)
                || map.get("ref").and_then(Value::as_str) == Some(capture)
                || map.values().any(|child| reads_capture(child, capture))
        }
        Value::Array(rows) => rows.iter().any(|child| reads_capture(child, capture)),
        _ => false,
    }
}

fn known_fields(value: &Value, allowed: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|map| map.keys().all(|key| allowed.contains(&key.as_str())))
}

/// True when the rehearsal evaluates every part of this expression. Anything
/// else keeps the whole procedure document, which the pinned runtime reads.
fn rehearsed_expression(node: &Value) -> bool {
    if let Some(lit) = node.get("lit") {
        return lit.is_boolean() || lit.is_number();
    }
    if let Some(name) = node["ref"].as_str() {
        let pile = ["zone.", "card.", "aim.zone."]
            .iter()
            .any(|kind| name.starts_with(kind));
        return if pile {
            node["reading"].is_string()
        } else {
            atom(name) && node.get("reading").is_none()
        };
    }
    if node["read"].is_string() {
        return node["reading"] == "sum";
    }
    if let Some(op) = node["calc"].as_str() {
        return matches!(op, "add" | "sub" | "gt" | "gte" | "lt" | "lte" | "eq")
            && node["of"]
                .as_array()
                .is_some_and(|of| of.len() == 2 && of.iter().all(rehearsed_expression));
    }
    node["all"]
        .as_array()
        .is_some_and(|rows| rows.iter().all(rehearsed_expression))
}

fn short_name(value: &Value) -> Option<&str> {
    value.as_str().filter(|id| atom(id))
}

/// Compare a natural sum with a settings target, then succeed on a tie.
///
/// The die sum is copied into a number total with no sheet bonus. `Ok(None)`
/// means this is not that document.
fn natural_follow(
    rest: &[Value],
    at: &str,
    cursor: usize,
    capture: &str,
    row: &Value,
    doc: &Ruleset,
    owned: &Owned,
) -> Result<Option<Vec<Piece>>, String> {
    if rest.len() != 6 {
        return Ok(None);
    }
    let path = |offset: usize| format!("{at}/steps/{}", cursor + 1 + offset);
    let copy = &rest[0];
    if !known_fields(copy, &["op", "name", "type", "value"])
        || copy["op"] != "set"
        || copy["type"] != "number"
        || !known_fields(&copy["value"], &["read", "reading"])
        || copy["value"]["read"] != capture
        || copy["value"]["reading"] != "sum"
    {
        return Ok(None);
    }
    let Some(total) = short_name(&copy["name"]) else {
        return Ok(None);
    };
    let compare = &rest[1];
    if !known_fields(compare, &["op", "as", "left", "right"])
        || compare["op"] != "compare"
        || !known_fields(&compare["left"], &["ref"])
        || compare["left"]["ref"] != total
        || !known_fields(&compare["right"], &["ref"])
    {
        return Ok(None);
    }
    let Some(margin) = short_name(&compare["as"]) else {
        return Ok(None);
    };
    let Some(target) = compare["right"]["ref"]
        .as_str()
        .and_then(|name| name.strip_prefix("value."))
        .filter(|id| atom(id))
    else {
        return Ok(None);
    };
    let flag = &rest[2];
    if !known_fields(flag, &["op", "name", "type", "value"])
        || flag["op"] != "set"
        || flag["type"] != "boolean"
        || !known_fields(&flag["value"], &["calc", "of"])
        || flag["value"]["calc"] != "gte"
    {
        return Ok(None);
    }
    let Some(success) = short_name(&flag["name"]) else {
        return Ok(None);
    };
    let Some(pair) = flag["value"]["of"]
        .as_array()
        .filter(|rows| rows.len() == 2)
    else {
        return Ok(None);
    };
    if !known_fields(&pair[0], &["ref"])
        || pair[0]["ref"] != margin
        || !known_fields(&pair[1], &["lit"])
        || pair[1]["lit"] != 0
    {
        return Ok(None);
    }
    let branch = &rest[3];
    if !known_fields(branch, &["op", "when", "then", "else", "label"])
        || branch["op"] != "branch"
        || !known_fields(&branch["when"], &["ref"])
        || branch["when"]["ref"] != success
        || !branch["then"].is_array()
    {
        return Ok(None);
    }
    if branch
        .get("else")
        .is_some_and(|else_steps| !else_steps.is_array())
    {
        return Ok(None);
    }
    let remembered = &rest[4];
    if !known_fields(remembered, &["op", "name", "type", "value"])
        || remembered["op"] != "set"
        || remembered["type"] != "number"
        || !known_fields(&remembered["value"], &["ref"])
    {
        return Ok(None);
    }
    let Some(clues) = short_name(&remembered["name"]) else {
        return Ok(None);
    };
    let Some(clue) = remembered["value"]["ref"]
        .as_str()
        .and_then(|name| name.strip_prefix("resource."))
        .filter(|id| atom(id))
    else {
        return Ok(None);
    };
    if !known_fields(&rest[5], &["op"]) || rest[5]["op"] != "commit" {
        return Ok(None);
    }
    let names = [capture, total, margin, success, clues];
    if names
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != names.len()
    {
        return Ok(None);
    }
    if !doc
        .rules
        .values
        .iter()
        .any(|value| value.owner == "settings" && value.id == target)
    {
        return Err(format!("{}: missing number value.{target}", path(1)));
    }
    let clue_key = format!("actor.resource.{clue}");
    if !owned.resources.contains_key(&clue_key) {
        return Err(format!("{}: missing resource {clue}", path(4)));
    }
    let then = effects(&branch["then"], &format!("{}/then", path(3)), owned)?;
    let fail = if branch.get("else").is_none() {
        Vec::new()
    } else {
        effects(&branch["else"], &format!("{}/else", path(3)), owned)?
    };
    let expected = [(total, "number"), (success, "boolean"), (clues, "number")];
    let declared = row.get("outputs").and_then(Value::as_array);
    let outputs_match = declared.is_some_and(|rows| {
        rows.len() == expected.len()
            && expected.iter().all(|(name, ty)| {
                rows.iter().any(|item| {
                    known_fields(item, &["name", "type"])
                        && item["name"] == *name
                        && item["type"] == *ty
                })
            })
    });
    if !outputs_match {
        return Err(format!(
            "{at}/outputs: expected the total, the success, and the clues"
        ));
    }
    Ok(Some(vec![
        // No sheet bonus: the natural sum is the total.
        Piece::Add {
            capture: capture.into(),
            right: Amount::Literal(0),
            output: total.into(),
        },
        Piece::Margin {
            left: total.into(),
            right: Amount::read(format!("settings.value.{target}")),
            capture: margin.into(),
        },
        Piece::Pass {
            margin: margin.into(),
            output: success.into(),
        },
        Piece::Branch {
            gate: success.into(),
            then,
            fail,
        },
        Piece::Remember {
            amount: Amount::read(clue_key),
            output: clues.into(),
        },
    ]))
}

/// The page 109 tail: add Insight, compare with the target, then succeed on a tie.
/// `Ok(None)` means this is not that document, so the caller keeps the
/// difficulty refusal. A matching document with a missing name is `Err`.
fn sum_follow(
    rest: &[Value],
    at: &str,
    cursor: usize,
    capture: &str,
    row: &Value,
    doc: &Ruleset,
    owned: &Owned,
) -> Result<Option<Vec<Piece>>, String> {
    if let Some(play) = natural_follow(rest, at, cursor, capture, row, doc, owned)? {
        return Ok(Some(play));
    }
    if rest.len() != 6 {
        return Ok(None);
    }
    let path = |offset: usize| format!("{at}/steps/{}", cursor + 1 + offset);
    let add = &rest[0];
    if !known_fields(add, &["op", "name", "type", "value"])
        || add["op"] != "set"
        || add["type"] != "number"
        || !known_fields(&add["value"], &["calc", "of"])
        || add["value"]["calc"] != "add"
    {
        return Ok(None);
    }
    let Some(total) = short_name(&add["name"]) else {
        return Ok(None);
    };
    let Some(terms) = add["value"]["of"].as_array().filter(|rows| rows.len() == 2) else {
        return Ok(None);
    };
    if !known_fields(&terms[0], &["read", "reading"])
        || terms[0]["read"] != capture
        || terms[0]["reading"] != "sum"
        || !known_fields(&terms[1], &["ref"])
    {
        return Ok(None);
    }
    let Some(bonus) = terms[1]["ref"]
        .as_str()
        .and_then(|name| name.strip_prefix("resource."))
        .filter(|id| atom(id))
    else {
        return Ok(None);
    };
    let compare = &rest[1];
    if !known_fields(compare, &["op", "as", "left", "right"])
        || compare["op"] != "compare"
        || !known_fields(&compare["left"], &["ref"])
        || compare["left"]["ref"] != total
        || !known_fields(&compare["right"], &["ref"])
    {
        return Ok(None);
    }
    let Some(margin) = short_name(&compare["as"]) else {
        return Ok(None);
    };
    let Some(target) = compare["right"]["ref"]
        .as_str()
        .and_then(|name| name.strip_prefix("value."))
        .filter(|id| atom(id))
    else {
        return Ok(None);
    };
    let flag = &rest[2];
    if !known_fields(flag, &["op", "name", "type", "value"])
        || flag["op"] != "set"
        || flag["type"] != "boolean"
        || !known_fields(&flag["value"], &["calc", "of"])
        || flag["value"]["calc"] != "gte"
    {
        return Ok(None);
    }
    let Some(success) = short_name(&flag["name"]) else {
        return Ok(None);
    };
    let Some(pair) = flag["value"]["of"]
        .as_array()
        .filter(|rows| rows.len() == 2)
    else {
        return Ok(None);
    };
    if !known_fields(&pair[0], &["ref"])
        || pair[0]["ref"] != margin
        || !known_fields(&pair[1], &["lit"])
        || pair[1]["lit"] != 0
    {
        return Ok(None);
    }
    let branch = &rest[3];
    if !known_fields(branch, &["op", "when", "then", "else", "label"])
        || branch["op"] != "branch"
        || !known_fields(&branch["when"], &["ref"])
        || branch["when"]["ref"] != success
        || !branch["then"].is_array()
    {
        return Ok(None);
    }
    if branch
        .get("else")
        .is_some_and(|else_steps| !else_steps.is_array())
    {
        return Ok(None);
    }
    let remembered = &rest[4];
    if !known_fields(remembered, &["op", "name", "type", "value"])
        || remembered["op"] != "set"
        || remembered["type"] != "number"
        || !known_fields(&remembered["value"], &["ref"])
    {
        return Ok(None);
    }
    let Some(clues) = short_name(&remembered["name"]) else {
        return Ok(None);
    };
    let Some(clue) = remembered["value"]["ref"]
        .as_str()
        .and_then(|name| name.strip_prefix("resource."))
        .filter(|id| atom(id))
    else {
        return Ok(None);
    };
    if !known_fields(&rest[5], &["op"]) || rest[5]["op"] != "commit" {
        return Ok(None);
    }
    let names = [capture, total, margin, success, clues];
    if names
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
        .len()
        != names.len()
    {
        return Ok(None);
    }
    let bonus_key = format!("actor.resource.{bonus}");
    if !owned.resources.contains_key(&bonus_key) {
        return Err(format!("{}: missing resource {bonus}", path(0)));
    }
    if !doc
        .rules
        .values
        .iter()
        .any(|value| value.owner == "settings" && value.id == target)
    {
        return Err(format!("{}: missing number value.{target}", path(1)));
    }
    let clue_key = format!("actor.resource.{clue}");
    if !owned.resources.contains_key(&clue_key) {
        return Err(format!("{}: missing resource {clue}", path(4)));
    }
    let then = effects(&branch["then"], &format!("{}/then", path(3)), owned)?;
    let fail = if branch.get("else").is_none() {
        Vec::new()
    } else {
        effects(&branch["else"], &format!("{}/else", path(3)), owned)?
    };
    let expected = [(total, "number"), (success, "boolean"), (clues, "number")];
    let declared = row.get("outputs").and_then(Value::as_array);
    let outputs_match = declared.is_some_and(|rows| {
        rows.len() == expected.len()
            && expected.iter().all(|(name, ty)| {
                rows.iter().any(|item| {
                    known_fields(item, &["name", "type"])
                        && item["name"] == *name
                        && item["type"] == *ty
                })
            })
    });
    if !outputs_match {
        return Err(format!(
            "{at}/outputs: expected the total, the success, and the clues"
        ));
    }
    Ok(Some(vec![
        Piece::Add {
            capture: capture.into(),
            right: Amount::read(bonus_key),
            output: total.into(),
        },
        Piece::Margin {
            left: total.into(),
            right: Amount::read(format!("settings.value.{target}")),
            capture: margin.into(),
        },
        Piece::Pass {
            margin: margin.into(),
            output: success.into(),
        },
        Piece::Branch {
            gate: success.into(),
            then,
            fail,
        },
        Piece::Remember {
            amount: Amount::read(clue_key),
            output: clues.into(),
        },
    ]))
}

fn against(roll: &Value, at: &str, id: &str, doc: &mut Ruleset) -> Result<Amount, String> {
    if let Some(name) = roll["against"]["ref"].as_str() {
        keys(&roll["against"], &["ref"], &format!("{at}/against"))?;
        let key = name
            .strip_prefix("value.")
            .ok_or_else(|| format!("{at}/against/ref: expected value reference"))?;
        if !doc
            .rules
            .values
            .iter()
            .any(|v| v.owner == "settings" && v.id == key)
        {
            return Err(format!("{at}/against/ref: missing number {name}"));
        }
        return Ok(Amount::read(format!("settings.value.{key}")));
    }
    keys(&roll["against"], &["lit"], &format!("{at}/against"))?;
    let target = whole(&roll["against"]["lit"], &format!("{at}/against/lit"))?;
    doc.rules.values.push(Field {
        owner: "actor".into(),
        id: id.into(),
        initial: TypedValue::Number(target),
    });
    Ok(Amount::read(format!("actor.value.{id}")))
}

fn die_for(
    roll: &Value,
    at: &str,
    procedure: &str,
    doc: &mut Ruleset,
    owned: &mut Owned,
) -> Result<String, String> {
    if let Some(name) = roll.get("instrument").and_then(Value::as_str) {
        if !atom(name) {
            return Err(format!("{at}/instrument: unsupported instrument"));
        }
        let key = format!("actor.die.{name}");
        if !owned.dice.contains_key(&key) {
            return Err(format!("{at}/instrument: missing instrument {name}"));
        }
        if let Some(sides) = roll.get("sides") {
            let sides = whole(sides, &format!("{at}/sides"))?;
            if !(2..=1000).contains(&sides) {
                return Err(format!("{at}/sides: expected 2 to 1000 faces"));
            }
        }
        return Ok(key);
    }
    let sides = whole(&roll["sides"], &format!("{at}/sides"))?;
    if !(2..=1000).contains(&sides) {
        return Err(format!("{at}/sides: expected 2 to 1000 faces"));
    }
    let key = format!("actor.die.{procedure}");
    if owned.dice.contains_key(&key) {
        return Err(format!("{at}/sides: this check already has a die"));
    }
    doc.rules.dice.push(Die {
        owner: "actor".into(),
        id: procedure.into(),
        faces: (1..=sides)
            .map(|n| Face {
                value: FaceValue::Number(n),
                weight: 1,
            })
            .collect(),
    });
    owned.dice.insert(key.clone(), format!("{at}/sides"));
    Ok(key)
}

fn is_margin_set(step: &Value, capture: &str, output: &str) -> bool {
    step == &json!({
        "op": "set",
        "name": output,
        "type": "boolean",
        "value": {"calc": "gte", "of": [{"read": capture, "reading": "margin"}, {"lit": 0}]}
    })
}

fn option_draft(row: &Value, path: &str, owned: &Owned) -> Result<OptionDraft, String> {
    keys(row, &["id", "label", "value", "effects"], path)?;
    let id = ident(&row["id"], &format!("{path}/id"))?;
    let label = row["label"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(id);
    let value = if row.get("value").is_none() {
        None
    } else if row["value"].is_boolean() {
        row["value"].as_bool()
    } else {
        return Err(format!("{path}/value: expected true or false"));
    };
    let effects = if row.get("effects").is_none() {
        Vec::new()
    } else {
        effects(&row["effects"], &format!("{path}/effects"), owned)?
    };
    Ok(OptionDraft {
        id: id.into(),
        label: label.into(),
        value,
        effects,
    })
}

fn same_effects(left: &[Effect], right: &[Effect]) -> bool {
    serde_json::to_value(left).ok() == serde_json::to_value(right).ok()
}

/// A procedure names a seat by the character id live play uses, or by the
/// authoring seat that import already wrote.
fn participant_owner(name: &str, path: &str) -> Result<String, String> {
    let owner = name
        .strip_suffix(".seat.player")
        .filter(|owner| atom(owner))
        .unwrap_or(name);
    if !atom(owner) {
        return Err(format!("{path}: expected a seat"));
    }
    Ok(owner.into())
}

fn ensure_player_seat(doc: &mut Ruleset, owner: &str) {
    if !doc.rules.owners.iter().any(|row| row.id == owner) {
        doc.rules.owners.push(Owner {
            id: owner.into(),
            scope: Scope::Character,
        });
    }
    if !doc
        .rules
        .seats
        .iter()
        .any(|seat| seat.owner == owner && seat.id == "player")
    {
        doc.rules.seats.push(Seat {
            id: "player".into(),
            owner: owner.into(),
            role: Access::Player,
        });
    }
}

fn read_participants(step: &Value, path: &str) -> Result<Vec<String>, String> {
    let Some(rows) = step.get("participants") else {
        return Ok(Vec::new());
    };
    if rows.is_null() {
        return Ok(Vec::new());
    }
    let rows = rows
        .as_array()
        .ok_or_else(|| format!("{path}/participants: expected a list of seats"))?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    if rows.len() < 2 {
        return Err(format!(
            "{path}/participants: a simultaneous choice names at least two seats"
        ));
    }
    let mut owners = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let name = row
            .as_str()
            .filter(|text| !text.trim().is_empty())
            .ok_or_else(|| format!("{path}/participants/{index}: expected a seat"))?;
        let owner = participant_owner(name, &format!("{path}/participants/{index}"))?;
        if owners.iter().any(|have| have == &owner) {
            return Err(format!(
                "{path}/participants/{index}: that seat is already named"
            ));
        }
        owners.push(owner);
    }
    Ok(owners)
}

fn window_step(step: &Value, path: &str) -> Result<Piece, String> {
    keys(
        step,
        &["op", "kind", "procedure", "optional", "prompt"],
        path,
    )?;
    let kind = match step["kind"].as_str() {
        Some("before") => Window::Before,
        Some("after") => Window::After,
        Some("reaction") => Window::Reaction,
        _ => return Err("Choose before, after, or a reaction for this window.".into()),
    };
    let optional = match (kind, step.get("optional")) {
        (Window::Before | Window::After, Some(flag)) if flag != true => {
            return Err("A before or after window can be passed.".into());
        }
        (Window::Reaction, Some(Value::Bool(flag))) => *flag,
        (Window::Reaction, None | Some(Value::Null)) => false,
        (Window::Reaction, Some(_)) => {
            return Err("A reaction says whether it can be passed.".into());
        }
        (_, _) => true,
    };
    if step
        .get("prompt")
        .is_some_and(|prompt| !prompt.is_string() && !prompt.is_null())
    {
        return Err("A window prompt is a sentence.".into());
    }
    let Some(procedure) = step["procedure"].as_str().filter(|id| atom(id)) else {
        return Err("Choose the procedure this window plays.".into());
    };
    Ok(Piece::Window {
        kind,
        procedure: procedure.to_string(),
        optional,
    })
}

fn window_name(kind: Window) -> &'static str {
    match kind {
        Window::Before => "before",
        Window::After => "after",
        Window::Action => "action",
        Window::Reaction => "reaction",
    }
}

/// A timing window or a reaction rehearses as an invoke. Play runs the named
/// procedure, including a roll, a choice, or a nested window.
fn bind_windows(doc: &mut Ruleset) -> Result<(), String> {
    let pending: Vec<(usize, usize, Window, String, bool)> = doc
        .rules
        .procedures
        .iter()
        .enumerate()
        .flat_map(|(proc_index, procedure)| {
            procedure
                .steps
                .iter()
                .enumerate()
                .filter_map(move |(step_index, step)| match step {
                    Step::Invoke {
                        ability,
                        window,
                        optional,
                    } if !ability.contains(".ability.")
                        && matches!(window, Window::Before | Window::After | Window::Reaction) =>
                    {
                        Some((proc_index, step_index, *window, ability.clone(), *optional))
                    }
                    _ => None,
                })
        })
        .collect();
    if pending.is_empty() {
        return Ok(());
    }
    if !doc
        .rules
        .object_types
        .iter()
        .any(|row| row.owner == "actor" && row.id == "window")
    {
        doc.rules.object_types.push(ObjectType {
            id: "window".into(),
            owner: "actor".into(),
            fields: vec![],
        });
    }
    for (proc_index, step_index, window, procedure_id, optional) in pending {
        let parent = doc.rules.procedures[proc_index].id.clone();
        if procedure_id == parent {
            return Err("A window cannot play the same procedure.".into());
        }
        let (owner, steps, costs) = {
            let helper = doc
                .rules
                .procedures
                .iter()
                .find(|row| row.id == procedure_id)
                .ok_or_else(|| "Choose a procedure that is still on this ruleset.".to_string())?;
            (
                helper.owner.clone(),
                helper.steps.clone(),
                helper.costs.clone(),
            )
        };
        let mut effects = Vec::new();
        let flat = steps.iter().all(|step| matches!(step, Step::Effect { .. }));
        if flat {
            for step in &steps {
                if let Step::Effect { effect } = step {
                    effects.push(effect.clone());
                }
            }
        } else {
            effects.push(Effect::Call {
                procedure: format!("{owner}.procedure.{procedure_id}"),
            });
        }
        if effects.is_empty() && costs.is_empty() {
            return Err("Choose a procedure this window can play.".into());
        }
        let costs = if flat { costs } else { Vec::new() };
        let template_id = format!("{procedure_id}-{}", window_name(window));
        if !atom(&template_id) {
            return Err("Choose the procedure this window plays.".into());
        }
        if !doc
            .rules
            .templates
            .iter()
            .any(|row| row.owner == "actor" && row.id == template_id)
        {
            doc.rules.templates.push(Template {
                id: template_id.clone(),
                owner: "actor".into(),
                object_type: "actor.type.window".into(),
                abilities: vec![Ability {
                    id: procedure_id.clone(),
                    window,
                    costs,
                    effects,
                }],
            });
        }
        doc.rules.procedures[proc_index].steps[step_index] = Step::Invoke {
            ability: format!("actor.template.{template_id}.ability.{procedure_id}"),
            window,
            optional,
        };
    }
    Ok(())
}

fn translate(row: &Value, at: &str, doc: &mut Ruleset, owned: &mut Owned) -> Result<(), String> {
    keys(
        row,
        &[
            "id",
            "label",
            "inputs",
            "outputs",
            "steps",
            "player_action",
            "automation_level",
            "actor",
            "cost",
            "available",
            "target",
            "group",
            "when",
        ],
        at,
    )?;
    let id = ident(&row["id"], &format!("{at}/id"))?;
    if row
        .get("inputs")
        .is_some_and(|x| x != &json!([]) && x != &json!([{"name":"actor","type":"entity"}]))
    {
        return Err(format!("{at}/inputs: expected only actor"));
    }
    if row.get("actor").is_some_and(|actor| actor != "self") {
        return Err(format!("{at}/actor: expected the acting character"));
    }
    let public = match row.get("player_action") {
        None | Some(Value::Null) => true,
        Some(Value::Bool(value)) => *value,
        Some(_) => return Err(format!("{at}/player_action: expected true or false")),
    };
    let automation_level = automation_of(row, at)?;
    let target = match row.get("target") {
        None => None,
        Some(value) if value == "other_actor" && public => Some(ProcedureTarget::OtherActor),
        Some(_) => {
            return Err(format!(
                "{at}/target: select another scene actor on a player action"
            ))
        }
    };
    let costs = procedure_costs(row, at, owned)?;
    let available = match row.get("available") {
        None | Some(Value::Null) => None,
        Some(value) => Some(parse_guard(value, at, owned)?),
    };
    let steps = row["steps"]
        .as_array()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("{at}/steps: expected at least one step"))?;
    let mut pieces = Vec::new();
    let mut cursor = 0;
    let mut bare_roll: Option<String> = None;
    while cursor < steps.len() {
        let step = &steps[cursor];
        let path = format!("{at}/steps/{cursor}");
        match step["op"].as_str().unwrap_or("") {
            "roll" => {
                // Mode is refused before a missing difficulty, so an unknown
                // reading is not reported as a roll that cannot carry steps.
                if let Some(mode) = step.get("mode") {
                    if mode.as_str() != Some("sum") {
                        return Err(format!("{path}/mode: unsupported field"));
                    }
                }
                keys(
                    step,
                    &[
                        "op",
                        "as",
                        "count",
                        "sides",
                        "against",
                        "source",
                        "instrument",
                        "mode",
                        "again",
                        "explode",
                    ],
                    &path,
                )?;
                let capture = ident(&step["as"], &format!("{path}/as"))?;
                if step["count"] != json!({"lit": 1})
                    || step.get("source").is_some_and(|s| s != "Character")
                {
                    return Err(format!("{path}: expected one die for the acting character"));
                }
                if step.get("explode").is_some_and(|flag| !flag.is_boolean()) {
                    return Err(format!(
                        "{path}/explode: use a boolean or choose a threshold in again"
                    ));
                }
                let die = die_for(step, &path, id, doc, owned)?;
                let again = match (step.get("again"), step.get("explode")) {
                    (None, None | Some(Value::Bool(false))) => None,
                    (Some(n), None) => Some(whole(n, &format!("{path}/again"))?),
                    (None, Some(Value::Bool(true))) => Some(
                        doc.rules
                            .dice
                            .iter()
                            .find(|d| format!("{}.die.{}", d.owner, d.id) == die)
                            .and_then(|d| {
                                d.faces
                                    .iter()
                                    .filter_map(|f| match f.value {
                                        FaceValue::Number(n) => Some(n),
                                        _ => None,
                                    })
                                    .max()
                            })
                            .ok_or_else(|| format!("{path}/explode: expected numeric faces"))?,
                    ),
                    _ => return Err(format!("{path}/again: choose one explosion policy")),
                };
                if again.is_some() && step.get("against").is_none() {
                    return Err(format!(
                        "{path}/against: expansion requires a numeric check"
                    ));
                }
                if step.get("against").is_none() {
                    let summed = step.get("mode").and_then(Value::as_str) == Some("sum");
                    if summed {
                        if let Some(play) =
                            sum_follow(&steps[cursor + 1..], at, cursor, capture, row, doc, owned)?
                        {
                            pieces.push(Piece::Sum {
                                die,
                                capture: capture.into(),
                            });
                            pieces.extend(play);
                            cursor = steps.len();
                            continue;
                        }
                    }
                    if summed
                        && steps[cursor + 1..]
                            .iter()
                            .any(|later| reads_capture(later, capture))
                    {
                        pieces.push(Piece::Sum {
                            die,
                            capture: capture.into(),
                        });
                        cursor += 1;
                        continue;
                    }
                    if steps.len() != 1 {
                        return Err(format!(
                            "{path}: a roll without a difficulty cannot carry other steps"
                        ));
                    }
                    if summed {
                        pieces.push(Piece::Sum {
                            die,
                            capture: capture.into(),
                        });
                    } else {
                        bare_roll = Some(die);
                    }
                    cursor += 1;
                    continue;
                }
                let comparison = steps.get(cursor + 1).ok_or_else(|| {
                    format!("{path}: expected a declared boolean margin comparison")
                })?;
                let output = comparison["name"].as_str().ok_or_else(|| {
                    format!("{at}/steps/{}/name: expected the result name", cursor + 1)
                })?;
                if !is_margin_set(comparison, capture, output) {
                    return Err(format!(
                        "{at}/steps/{}: expected a declared boolean margin comparison",
                        cursor + 1
                    ));
                }
                if row["outputs"] != json!([{"name": output, "type": "boolean"}]) {
                    return Err(format!(
                        "{at}/outputs: expected the boolean result {output}"
                    ));
                }
                pieces.push(Piece::Check {
                    die,
                    again,
                    against: against(step, &path, id, doc)?,
                    capture: capture.into(),
                    output: output.into(),
                });
                cursor += 2;
            }
            "choice" => {
                keys(
                    step,
                    &[
                        "op",
                        "as",
                        "type",
                        "prompt",
                        "options",
                        "participant",
                        "participants",
                        "label",
                    ],
                    &path,
                )?;
                if step.get("participant").is_some_and(|p| p != "player") {
                    return Err(format!(
                        "{path}/participant: a GM ruling stays on the live desk"
                    ));
                }
                let participants = read_participants(step, &path)?;
                if participants.len() < 2 && step.get("type").is_some_and(|t| t != "boolean") {
                    return Err(format!("{path}/type: expected a boolean choice"));
                }
                if participants.len() >= 2
                    && step
                        .get("type")
                        .is_some_and(|t| t != "boolean" && !t.is_null())
                {
                    return Err(format!("{path}/type: expected a boolean choice"));
                }
                let name = ident(&step["as"], &format!("{path}/as"))?;
                let prompt = step["prompt"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| format!("{path}/prompt: expected a prompt"))?;
                let options = step["options"]
                    .as_array()
                    .filter(|rows| rows.len() >= 2)
                    .ok_or_else(|| format!("{path}/options: expected at least two answers"))?;
                let options = options
                    .iter()
                    .enumerate()
                    .map(|(i, option)| option_draft(option, &format!("{path}/options/{i}"), owned))
                    .collect::<Result<Vec<_>, _>>()?;
                if participants.len() >= 2 {
                    for (index, option) in options.iter().enumerate() {
                        if !option.effects.is_empty() {
                            return Err(format!(
                                "{path}/options/{index}/effects: a simultaneous choice continues after every seat answers"
                            ));
                        }
                    }
                }
                pieces.push(Piece::Choice {
                    name: name.into(),
                    prompt: prompt.into(),
                    options,
                    participants,
                });
                cursor += 1;
            }
            "branch" => {
                keys(step, &["op", "when", "then", "else", "label"], &path)?;
                let then = effects(&step["then"], &format!("{path}/then"), owned)?;
                let fail = if step.get("else").is_none() {
                    Vec::new()
                } else {
                    effects(&step["else"], &format!("{path}/else"), owned)?
                };
                if step["when"]["ref"].is_string() {
                    keys(&step["when"], &["ref"], &format!("{path}/when"))?;
                    pieces.push(Piece::Branch {
                        gate: step["when"]["ref"].as_str().unwrap().into(),
                        then,
                        fail,
                    });
                } else if step["when"]["lit"] == true && fail.is_empty() {
                    keys(&step["when"], &["lit", "type"], &format!("{path}/when"))?;
                    if step["when"].get("type").is_some_and(|t| t != "boolean") {
                        return Err(format!("{path}/when/type: expected a boolean"));
                    }
                    pieces.push(Piece::Always(then));
                } else if rehearsed_expression(&step["when"]) {
                    pieces.push(Piece::WhenCalc {
                        when: step["when"].clone(),
                        then,
                        fail,
                    });
                } else {
                    return Err(format!("{path}/when: unsupported condition"));
                }
                cursor += 1;
            }
            "compare" => {
                keys(
                    step,
                    &["op", "as", "left", "right", "lower_wins", "label"],
                    &path,
                )?;
                if step.get("lower_wins").is_some_and(|flag| flag != false) {
                    return Err(format!(
                        "{path}/lower_wins: this comparison keeps the higher side"
                    ));
                }
                let name = ident(&step["as"], &format!("{path}/as"))?;
                pieces.push(Piece::Diff {
                    name: name.into(),
                    left: amount_of(&step["left"], &format!("{path}/left"), owned)?,
                    right: amount_of(&step["right"], &format!("{path}/right"), owned)?,
                });
                cursor += 1;
            }
            "set" => {
                keys(step, &["op", "name", "type", "value", "label"], &path)?;
                let name = ident(&step["name"], &format!("{path}/name"))?;
                let kind = step.get("type").and_then(Value::as_str).unwrap_or("number");
                if kind != "number" && kind != "boolean" {
                    return Err(format!("{path}/type: expected a number or a boolean"));
                }
                if !rehearsed_expression(&step["value"]) {
                    return Err(format!("{path}/value: unsupported condition"));
                }
                pieces.push(Piece::Hold {
                    name: name.into(),
                    kind: kind.into(),
                    value: step["value"].clone(),
                });
                cursor += 1;
            }
            "adjust" | "advance" | "condition" | "call" => {
                let effect = effect_one(step, &path, owned)?
                    .ok_or_else(|| format!("{path}: unsupported effect"))?;
                pieces.push(Piece::Always(vec![effect]));
                cursor += 1;
            }
            "emit" => {
                let effect = grant_fact(step, &path, doc)?;
                pieces.push(Piece::Always(vec![effect]));
                cursor += 1;
            }
            "move" => {
                let effect = move_card(step, &path, doc)?;
                pieces.push(Piece::Always(vec![effect]));
                cursor += 1;
            }
            "face" => {
                let effect = raise_face(step, &path, doc, owned)?;
                pieces.push(Piece::Always(vec![effect]));
                cursor += 1;
            }
            "pool" => {
                let effect = open_pool(step, &path, doc)?;
                pieces.push(Piece::Always(vec![effect]));
                cursor += 1;
            }
            "react" => {
                let effect = react_to(step, &path, doc)?;
                pieces.push(Piece::Always(vec![effect]));
                cursor += 1;
            }
            "strike" => {
                let effect = strike(step, &path)?;
                pieces.push(Piece::Always(vec![effect]));
                cursor += 1;
            }
            "commit" => {
                keys(step, &["op"], &path)?;
                cursor += 1;
            }
            "wait" => {
                pieces.push(window_step(step, &path)?);
                cursor += 1;
            }
            _ => return Err(format!("{path}: unsupported operation")),
        }
    }
    let mut typed = Vec::new();
    if let Some(die) = bare_roll {
        typed.push(Step::Roll { die });
    }
    let mut index = 0;
    while index < pieces.len() {
        match &pieces[index] {
            Piece::Check {
                die,
                again,
                against,
                capture,
                output,
            } => typed.push(Step::Check {
                die: die.clone(),
                again: *again,
                against: against.clone(),
                capture: capture.clone(),
                output: output.clone(),
            }),
            Piece::Sum { die, capture } => typed.push(Step::Sum {
                die: die.clone(),
                capture: capture.clone(),
            }),
            Piece::Add {
                capture,
                right,
                output,
            } => typed.push(Step::Add {
                capture: capture.clone(),
                right: right.clone(),
                output: output.clone(),
            }),
            Piece::Margin {
                left,
                right,
                capture,
            } => typed.push(Step::Margin {
                left: left.clone(),
                right: right.clone(),
                capture: capture.clone(),
            }),
            Piece::Pass { margin, output } => typed.push(Step::Pass {
                margin: margin.clone(),
                output: output.clone(),
            }),
            Piece::Remember { amount, output } => typed.push(Step::Remember {
                amount: amount.clone(),
                output: output.clone(),
            }),
            Piece::Diff { name, left, right } => typed.push(Step::Diff {
                name: name.clone(),
                left: left.clone(),
                right: right.clone(),
            }),
            Piece::Hold { name, kind, value } => typed.push(Step::Hold {
                name: name.clone(),
                kind: kind.clone(),
                value: JsonExpr(value.clone()),
            }),
            Piece::WhenCalc { when, then, fail } => typed.push(Step::WhenCalc {
                when: JsonExpr(when.clone()),
                pass: then.clone(),
                fail: fail.clone(),
            }),
            Piece::Always(list) => {
                for effect in list {
                    typed.push(Step::Effect {
                        effect: effect.clone(),
                    });
                }
            }
            Piece::Choice {
                name,
                prompt,
                options,
                participants,
            } => {
                let mut options = options.clone();
                let together = participants.len() >= 2;
                if together {
                    if let Some(Piece::Branch { gate, .. }) = pieces.get(index + 1) {
                        if gate == name {
                            return Err(format!(
                                "{at}/steps: a simultaneous choice continues after every seat answers"
                            ));
                        }
                    }
                } else if let Some(Piece::Branch { gate, then, fail }) = pieces.get(index + 1) {
                    if gate == name {
                        let mut saw_true = false;
                        let mut saw_false = false;
                        for option in &mut options {
                            let side = match option.value {
                                Some(true) => {
                                    saw_true = true;
                                    then
                                }
                                Some(false) => {
                                    saw_false = true;
                                    fail
                                }
                                None => {
                                    return Err(format!(
                                        "{at}/steps: the branch needs a true and a false answer"
                                    ));
                                }
                            };
                            if option.effects.is_empty() {
                                option.effects = side.clone();
                            } else if !same_effects(&option.effects, side) {
                                return Err(format!(
                                    "{at}/steps: the choice and its branch name different effects"
                                ));
                            }
                        }
                        if !saw_true || !saw_false {
                            return Err(format!(
                                "{at}/steps: the branch needs a true and a false answer"
                            ));
                        }
                        index += 1;
                    }
                }
                let seats: Vec<String> = participants
                    .iter()
                    .map(|owner| format!("{owner}.seat.player"))
                    .collect();
                for owner in participants {
                    ensure_player_seat(doc, owner);
                }
                let seat = seats
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "actor.seat.player".into());
                typed.push(Step::Choice {
                    seat,
                    prompt: prompt.clone(),
                    options: options
                        .into_iter()
                        .map(|option| ChoiceOption {
                            id: option.id,
                            label: option.label,
                            effects: option.effects,
                        })
                        .collect(),
                    participants: if together { seats } else { Vec::new() },
                });
            }
            Piece::Branch { gate, then, fail } => {
                let known = typed.iter().any(|step| match step {
                    Step::Check { output, .. } | Step::Pass { output, .. } => output == gate,
                    Step::Hold { name, kind, .. } => name == gate && kind == "boolean",
                    _ => false,
                });
                if !known {
                    return Err(format!("{at}/steps: unsupported condition {gate}"));
                }
                typed.push(Step::When {
                    output: gate.clone(),
                    pass: then.clone(),
                    fail: fail.clone(),
                });
            }
            Piece::Window {
                kind,
                procedure,
                optional,
            } => typed.push(Step::Invoke {
                ability: procedure.clone(),
                window: *kind,
                optional: *optional,
            }),
        }
        index += 1;
    }
    if typed.is_empty() {
        return Err(format!("{at}/steps: expected at least one step"));
    }
    if !typed.iter().any(|step| {
        matches!(
            step,
            Step::Check { .. } | Step::Pass { .. } | Step::Diff { .. } | Step::Hold { .. }
        )
    }) && row.get("outputs").is_some_and(|v| v != &json!([]))
    {
        return Err(format!("{at}/outputs: this procedure declares no result"));
    }
    let procedure = format!("actor.procedure.{id}");
    doc.presentation.labels.insert(
        procedure.clone(),
        row["label"].as_str().unwrap_or(id).into(),
    );
    doc.rules.procedures.push(Procedure {
        owner: "actor".into(),
        id: id.into(),
        access: if public {
            Access::Player
        } else {
            Access::Helper
        },
        automation_level,
        steps: typed,
        costs,
        available,
        target,
    });
    if public {
        doc.rules.actions.push(Action {
            owner: "actor".into(),
            id: id.into(),
            procedure,
            seat: "actor.seat.player".into(),
        });
    }
    Ok(())
}

pub fn import_checks(source: &Value) -> Result<Value, String> {
    if source["procedures"].get("binding_version").is_none() {
        return import_bound(source);
    }
    // The author's faults are reported on the document the author wrote.
    refuse_diagnosed(source)?;
    let mut bound = source.clone();
    bound["procedures"] = crate::input_sources::lower(bound["procedures"].take())?;
    let mut imported = import_bound(&bound)?;
    if imported.get("original").is_some() {
        imported["original"] = source.clone();
    }
    Ok(imported)
}

fn import_bound(source: &Value) -> Result<Value, String> {
    match import_narrow_checks(source) {
        Ok(imported) => {
            refuse_diagnosed(source)?;
            Ok(imported)
        }
        Err(narrow) if unsupported_shape(&narrow) => match accept_procedure_document(source) {
            Some(Ok(imported)) => {
                refuse_diagnosed(source)?;
                Ok(imported)
            }
            Some(Err(reason)) if reason.contains("/mode:") || reason.contains("/op:") => {
                Err(reason)
            }
            Some(Err(reason)) => {
                if let Err(diagnosed) = refuse_diagnosed(source) {
                    Err(diagnosed)
                } else {
                    Err(reason)
                }
            }
            None => {
                if let Err(diagnosed) = refuse_diagnosed(source) {
                    Err(diagnosed)
                } else {
                    Err(narrow)
                }
            }
        },
        Err(narrow) => Err(narrow),
    }
}

fn refuse_diagnosed(source: &Value) -> Result<(), String> {
    let Some(document) = source.get("procedures") else {
        return Ok(());
    };
    let faults = crate::procedure_diagnose::diagnose(document);
    if let Some(first) = faults.first() {
        return Err(format!("{}: {}", first.path, first.message));
    }
    Ok(())
}

fn unsupported_shape(message: &str) -> bool {
    [
        "unsupported field",
        "unsupported operation",
        "unsupported effect",
        "unsupported condition",
        "expected one die",
        "declared boolean margin",
        "cannot carry other steps",
    ]
    .iter()
    .any(|needle| message.contains(needle))
}

/// Translate the narrow imported check into an authoring ruleset.
fn import_narrow_checks(source: &Value) -> Result<Value, String> {
    if source["family"] != "blank"
        || source["sheet"] != "written"
        || source.get("built_in").is_some_and(|b| b != false)
        || source
            .get("runtime_status")
            .is_some_and(|s| s != "procedures")
    {
        return Err("Only written blank profiles are eligible. Keep the existing runtime.".into());
    }
    let body = &source["procedures"];
    keys(
        body,
        &[
            "version",
            "binding_version",
            "revision",
            "procedures",
            "values",
            "resources",
            "tracks",
            "conditions",
            "instruments",
            "facts",
            "presents",
            "zones",
            "cards",
            "dice",
            "pools",
            "pool",
            "blows",
        ],
        "/procedures",
    )?;
    for key in ["pools", "pool"] {
        let Some(pools) = body.get(key).filter(|value| !value.is_null()) else {
            continue;
        };
        let map = pools
            .as_object()
            .ok_or_else(|| format!("/procedures/{key}: expected an object"))?;
        for (name, count) in map {
            if !atom(name) {
                return Err(format!("/procedures/{key}: unknown attribute {name}"));
            }
            let amount = whole(count, &format!("/procedures/{key}/{name}"))?;
            if amount < 1 {
                return Err(format!(
                    "/procedures/{key}/{name}: expected a positive amount"
                ));
            }
        }
    }
    if let Some(blows) = body.get("blows").filter(|value| !value.is_null()) {
        let rows = blows
            .as_array()
            .ok_or_else(|| "/procedures/blows: expected a list".to_string())?;
        for (index, row) in rows.iter().enumerate() {
            let path = format!("/procedures/blows/{index}");
            keys(row, &["id", "face", "ac", "to_hit", "defence"], &path)?;
            ident(&row["id"], &format!("{path}/id"))?;
            whole(&row["face"], &format!("{path}/face"))?;
            whole(&row["ac"], &format!("{path}/ac"))?;
            if row.get("to_hit").is_some() {
                whole(&row["to_hit"], &format!("{path}/to_hit"))?;
            }
            if row.get("defence").is_some() {
                whole(&row["defence"], &format!("{path}/defence"))?;
            }
        }
    }
    let rows = body["procedures"]
        .as_array()
        .filter(|v| !v.is_empty() && body["version"] == 1)
        .ok_or("Expected a nonempty v1 procedure section")?;
    let mut draft = Ruleset {
        format: Version::AuthoringV2,
        presentation: Presentation {
            title: source["name"].as_str().unwrap_or("Imported checks").into(),
            labels: BTreeMap::new(),
            panels: vec![],
            advice: vec![],
        },
        rules: Rules {
            owners: vec![Owner {
                id: "actor".into(),
                scope: Scope::Character,
            }],
            seats: vec![Seat {
                id: "player".into(),
                owner: "actor".into(),
                role: Access::Player,
            }],
            ..Rules::default()
        },
    };
    let mut sources = BTreeMap::new();
    let mut owned = Owned {
        resources: BTreeMap::new(),
        tracks: BTreeMap::new(),
        conditions: BTreeMap::new(),
        dice: BTreeMap::new(),
        face_caps: BTreeMap::new(),
    };
    if let Some(values) = optional_rows(body, "values")? {
        draft.rules.owners.push(Owner {
            id: "settings".into(),
            scope: Scope::Global,
        });
        for (i, v) in values.iter().enumerate() {
            let path = format!("/procedures/values/{i}");
            keys(v, &["id", "label", "type", "initial"], &path)?;
            let id = ident(&v["id"], &format!("{path}/id"))?;
            if v["type"] != "number" {
                return Err(format!("{path}/type: expected number"));
            }
            let initial = whole(&v["initial"], &format!("{path}/initial"))?;
            let key = format!("settings.value.{id}");
            draft.rules.values.push(Field {
                owner: "settings".into(),
                id: id.into(),
                initial: TypedValue::Number(initial),
            });
            if let Some(label) = v["label"].as_str() {
                draft.presentation.labels.insert(key.clone(), label.into());
            }
            sources.insert(key, format!("{path}/initial"));
        }
    }
    for (key, kind) in [("resources", "resource"), ("tracks", "track")] {
        if let Some(rows) = optional_rows(body, key)? {
            for (i, row) in rows.iter().enumerate() {
                let path = format!("/procedures/{key}/{i}");
                balance(row, &path, kind, &mut draft, &mut owned)?;
                let id = row["id"].as_str().unwrap();
                let owner = if row.get("owner").is_some_and(|value| value == "shared") {
                    "table"
                } else {
                    "actor"
                };
                sources.insert(format!("{owner}.{kind}.{id}"), format!("{path}/initial"));
            }
        }
    }
    if let Some(rows) = optional_rows(body, "conditions")? {
        for (i, row) in rows.iter().enumerate() {
            let path = format!("/procedures/conditions/{i}");
            keys(row, &["id", "label", "turns"], &path)?;
            let id = ident(&row["id"], &format!("{path}/id"))?;
            let turns = u32::try_from(whole(&row["turns"], &format!("{path}/turns"))?)
                .map_err(|_| format!("{path}/turns: expected a positive duration"))?;
            if turns == 0 {
                return Err(format!("{path}/turns: expected a positive duration"));
            }
            let key = format!("actor.condition.{id}");
            if owned.conditions.insert(key.clone(), turns).is_some() {
                return Err(format!("{path}/id: duplicate condition"));
            }
            draft.rules.conditions.push(Condition {
                owner: "actor".into(),
                id: id.into(),
                modifiers: vec![],
                turns,
            });
            if let Some(label) = row["label"].as_str() {
                draft.presentation.labels.insert(key.clone(), label.into());
            }
            sources.insert(key, path);
        }
    }
    if let Some(rows) = optional_rows(body, "facts")? {
        for (i, row) in rows.iter().enumerate() {
            let path = format!("/procedures/facts/{i}");
            let id = if row.is_string() {
                ident(row, &path)?
            } else {
                keys(row, &["id", "label", "type"], &path)?;
                if row.get("type").is_some_and(|value| value != "fact") {
                    return Err(format!("{path}/type: expected a fact"));
                }
                ident(&row["id"], &format!("{path}/id"))?
            };
            if draft.rules.facts.iter().any(|fact| fact.id == id) {
                return Err(format!("{path}: duplicate fact"));
            }
            draft.rules.facts.push(Fact {
                owner: "actor".into(),
                id: id.into(),
            });
            if let Some(label) = row.get("label").and_then(Value::as_str) {
                draft
                    .presentation
                    .labels
                    .insert(format!("actor.fact.{id}"), label.into());
            }
        }
    }
    import_zones(body, &mut draft)?;
    import_cards(body, &mut draft)?;
    import_dice(body, &mut draft, &mut owned)?;
    if let Some(rows) = optional_rows(body, "instruments")? {
        for (i, row) in rows.iter().enumerate() {
            let path = format!("/procedures/instruments/{i}");
            keys(row, &["id", "label", "faces"], &path)?;
            let id = ident(&row["id"], &format!("{path}/id"))?;
            let key = format!("actor.die.{id}");
            if owned.dice.contains_key(&key) {
                return Err(format!("{path}/id: duplicate instrument"));
            }
            draft.rules.dice.push(Die {
                owner: "actor".into(),
                id: id.into(),
                faces: faces(&row["faces"], &format!("{path}/faces"))?,
            });
            owned.dice.insert(key.clone(), format!("{path}/faces"));
            if let Some(label) = row["label"].as_str() {
                draft.presentation.labels.insert(key, label.into());
            }
            sources.insert(format!("actor.die.{id}"), format!("{path}/faces"));
        }
    }
    for (i, row) in rows.iter().enumerate() {
        let path = format!("/procedures/procedures/{i}");
        translate(row, &path, &mut draft, &mut owned)?;
        let id = row["id"].as_str().unwrap();
        if let Some(steps) = row["steps"].as_array() {
            if let Some((n, roll)) = steps
                .iter()
                .enumerate()
                .find(|(_, step)| step["op"] == "roll")
            {
                if roll["against"].get("lit").is_some() {
                    sources.insert(
                        format!("actor.value.{id}"),
                        format!("{path}/steps/{n}/against/lit"),
                    );
                }
                if roll.get("instrument").is_none() {
                    sources.insert(format!("actor.die.{id}"), format!("{path}/steps/{n}/sides"));
                }
            }
        }
        sources.insert(format!("actor.procedure.{id}"), path);
    }
    bind_windows(&mut draft)?;
    if let Some(presents) = body.get("presents").filter(|v| !v.is_null()) {
        import_book(source, presents, &mut draft)?;
    }
    let result = compile(&draft);
    if !result.diagnostics.is_empty() {
        return Err(json!(result.diagnostics).to_string());
    }
    let outside: Vec<_> = source
        .as_object()
        .unwrap()
        .keys()
        .filter(|k| k.as_str() != "procedures")
        .collect();
    Ok(
        json!({"scope":"procedures_only","original":source,"draft":draft,"source_paths":sources,"outside_scope":outside}),
    )
}

const PROCEDURE_OPS: &[&str] = &[
    "roll",
    "read",
    "compare",
    "set",
    "adjust",
    "condition",
    "choice",
    "unseal",
    "each_answer",
    "wait",
    "call",
    "repeat",
    "branch",
    "commit",
    "cancel",
    "draw",
    "shuffle",
    "move",
    "place",
    "amend",
    "face",
    "pool",
    "react",
    "strike",
    "reveal",
    "search",
    "exchange",
    "exhaust",
    "ready",
    "token_draw",
    "token_transfer",
    "token_face",
    "token_return",
    "effect",
    "emit",
    "end",
    "advance",
    "unlock",
    "target",
    "reroll",
    "turn",
    "board",
    "seat",
    "trick",
    "register",
    "draft",
    "refill",
    "perform",
    "slide",
    "pull",
    "prove",
    "shift",
    "send",
    "attach",
    "climb",
    "lay",
    "gather",
    "select",
    "recheck",
    "contest",
    "grade",
    "spin",
    "pay",
    "pot",
    "respond",
    "affect",
];
const PROCEDURE_MODES: &[&str] = &["sum", "highest", "lowest", "successes", "pool"];

/// Accept a version-1 procedure document the pin can run when the narrow
/// importer cannot translate it. The document stays the procedure document.
fn accept_procedure_document(source: &Value) -> Option<Result<Value, String>> {
    if source["family"] != "blank"
        || source["sheet"] != "written"
        || source.get("built_in").is_some_and(|b| b != false)
        || source
            .get("runtime_status")
            .is_some_and(|s| s != "procedures")
    {
        return None;
    }
    let body = source.get("procedures")?;
    if body.get("version").and_then(Value::as_i64) != Some(1) {
        return Some(Err("/procedures/version: version 1 is required".into()));
    }
    if body
        .get("revision")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|revision| !revision.is_empty())
        .is_none()
    {
        return Some(Err(
            "/procedures/revision: a ruleset revision is required".into()
        ));
    }
    let rows = body.get("procedures").and_then(Value::as_array)?;
    if rows.is_empty() {
        return None;
    }
    for (index, row) in rows.iter().enumerate() {
        let path = format!("/procedures/procedures/{index}");
        if row
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .is_none()
        {
            return Some(Err(format!("{path}/id: a procedure needs an id")));
        }
        let Some(steps) = row.get("steps").and_then(Value::as_array) else {
            return Some(Err(format!("{path}/steps: expected at least one step")));
        };
        if steps.is_empty() {
            return Some(Err(format!("{path}/steps: expected at least one step")));
        }
        if let Err(message) = check_procedure_steps(steps, &format!("{path}/steps")) {
            return Some(Err(message));
        }
    }
    if let Err(message) = check_procedure_bindings(body) {
        return Some(Err(message));
    }
    let outside: Vec<_> = source
        .as_object()
        .map(|object| {
            object
                .keys()
                .filter(|key| key.as_str() != "procedures")
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    Some(Ok(json!({
        "scope": "procedure_document",
        "original": source,
        "document": body,
        "draft": Value::Null,
        "source_paths": {},
        "outside_scope": outside,
    })))
}

fn check_procedure_bindings(body: &Value) -> Result<(), String> {
    let ids = |key: &str| -> Vec<String> {
        body.get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_string))
            .collect()
    };
    let resources = ids("resources");
    let tracks = ids("tracks");
    let facts: Vec<String> = body
        .get("facts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| {
            row.as_str()
                .map(str::to_string)
                .or_else(|| row.get("id").and_then(Value::as_str).map(str::to_string))
        })
        .collect();
    let procedures = ids("procedures");
    if let Some(rows) = body.get("resources").and_then(Value::as_array) {
        for (index, row) in rows.iter().enumerate() {
            if row.get("other_write").and_then(Value::as_bool) == Some(true)
                && row.get("owner").and_then(Value::as_str) != Some("personal")
            {
                return Err(format!(
                    "/procedures/resources/{index}: declare personal ownership before granting access"
                ));
            }
        }
    }
    if let Some(rows) = body.get("dice").and_then(Value::as_array) {
        for (index, die) in rows.iter().enumerate() {
            let cap = die.get("cap").and_then(Value::as_i64).unwrap_or(0);
            if cap < 1 {
                return Err(format!(
                    "/procedures/dice/{index}/cap: expected a positive cap"
                ));
            }
            for (face_index, face) in die
                .get("faces")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
            {
                let Some(map) = face.as_object() else {
                    return Err(format!(
                        "/procedures/dice/{index}/faces/{face_index}: expected a face"
                    ));
                };
                let mut total = 0;
                for (attribute, count) in map {
                    let Some(pips) = count.as_i64().filter(|n| *n > 0) else {
                        return Err(format!(
                            "/procedures/dice/{index}/faces/{face_index}/{attribute}: expected a positive pip count"
                        ));
                    };
                    total += pips;
                }
                if total > cap {
                    return Err(format!(
                        "/procedures/dice/{index}/faces/{face_index}: a face may hold at most {cap} points"
                    ));
                }
            }
        }
    }
    let rows = body
        .get("procedures")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for (index, row) in rows.iter().enumerate() {
        if let Some(costs) = row.get("cost").and_then(Value::as_array) {
            for cost in costs {
                if let Some(resource) = cost.get("resource").and_then(Value::as_str) {
                    if !resources.iter().any(|id| id == resource) {
                        return Err(format!(
                            "/procedures/procedures/{index}/cost: missing reference {resource}"
                        ));
                    }
                }
            }
        }
        if let Some(steps) = row.get("steps").and_then(Value::as_array) {
            check_step_bindings(steps, &resources, &tracks, &facts, &procedures)?;
        }
    }
    Ok(())
}

fn check_step_bindings(
    steps: &[Value],
    resources: &[String],
    tracks: &[String],
    facts: &[String],
    procedures: &[String],
) -> Result<(), String> {
    for step in steps {
        if let Some(resource) = step.get("resource").and_then(Value::as_str) {
            if !resources.iter().any(|id| id == resource) {
                return Err(format!("missing reference {resource}"));
            }
        }
        if let Some(track) = step.get("track").and_then(Value::as_str) {
            if !tracks.iter().any(|id| id == track) {
                return Err(format!("missing reference {track}"));
            }
        }
        if step.get("op").and_then(Value::as_str) == Some("call") {
            if let Some(called) = step.get("procedure").and_then(Value::as_str) {
                if !procedures.iter().any(|id| id == called) {
                    return Err(format!("missing reference {called}"));
                }
            }
        }
        if step.get("op").and_then(Value::as_str) == Some("emit") {
            if let Some(fact) = step.pointer("/payload/fact").and_then(Value::as_str) {
                if !facts.iter().any(|id| id == fact) {
                    return Err(format!("missing fact {fact}"));
                }
            }
        }
        if step.get("op").and_then(Value::as_str) == Some("strike") {
            if let Some(sides) = step.get("sides").and_then(Value::as_i64) {
                if !(2..=1000).contains(&sides) {
                    return Err("/steps/0/sides: expected a die from 2 to 1000".into());
                }
            }
            if let Some(cost) = step.get("cost").and_then(Value::as_i64) {
                if cost < 1 {
                    return Err("/steps/0/cost: expected a positive cost".into());
                }
            }
        }
        for key in ["steps", "then", "else", "body"] {
            if let Some(nested) = step.get(key).and_then(Value::as_array) {
                check_step_bindings(nested, resources, tracks, facts, procedures)?;
            }
        }
    }
    Ok(())
}

fn check_procedure_steps(steps: &[Value], path: &str) -> Result<(), String> {
    for (index, step) in steps.iter().enumerate() {
        let at = format!("{path}/{index}");
        let op = step.get("op").and_then(Value::as_str).unwrap_or("");
        if !PROCEDURE_OPS.contains(&op) {
            return Err(format!("{at}/op: unknown operation"));
        }
        if op == "roll" {
            if let Some(mode) = step.get("mode") {
                let mode = mode.as_str().unwrap_or("");
                if !PROCEDURE_MODES.contains(&mode) {
                    return Err(format!("{at}/mode: unknown die reading"));
                }
            }
            if let Some(keep) = step.get("keep") {
                if !matches!(keep.as_str(), Some("highest" | "lowest")) {
                    return Err(format!("{at}/keep: keep the highest or the lowest faces"));
                }
            }
        }
        for key in ["steps", "then", "else", "body"] {
            if let Some(nested) = step.get(key).and_then(Value::as_array) {
                check_procedure_steps(nested, &format!("{at}/{key}"))?;
            }
        }
    }
    Ok(())
}
