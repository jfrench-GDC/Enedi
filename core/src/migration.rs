//! Import the procedure section only. Never overwrite an original profile.
//!
//! A written blank profile may contain numeric checks, named dice, player
//! choices, conditional effects, costs, availability guards, helper calls and
//! Book links. Anything else is refused. The live runner is not modified and
//! still rolls `sides`.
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

fn atom(id: &str) -> bool {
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
    Err(format!("{path}: expected a number, a symbol or blank"))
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
    resources: BTreeMap<String, ()>,
    tracks: BTreeMap<String, ()>,
    conditions: BTreeMap<String, u32>,
    dice: BTreeMap<String, String>,
}

fn balance(
    row: &Value,
    path: &str,
    kind: &str,
    doc: &mut Ruleset,
    owned: &mut Owned,
) -> Result<(), String> {
    let allowed: &[&str] = if kind == "resource" {
        &["id", "label", "min", "max", "initial", "owner"]
    } else {
        &["id", "label", "min", "max", "initial"]
    };
    keys(row, allowed, path)?;
    let id = ident(&row["id"], &format!("{path}/id"))?;
    if let Some(owner) = row.get("owner") {
        if owner != "personal" {
            return Err(format!("{path}/owner: expected the acting character"));
        }
    }
    let min = whole(&row["min"], &format!("{path}/min"))?;
    let max = whole(&row["max"], &format!("{path}/max"))?;
    let initial = whole(&row["initial"], &format!("{path}/initial"))?;
    let key = format!("actor.{kind}.{id}");
    let bag = if kind == "resource" {
        &mut owned.resources
    } else {
        &mut owned.tracks
    };
    if bag.insert(key.clone(), ()).is_some() {
        return Err(format!("{path}/id: duplicate {kind}"));
    }
    let row_balance = Balance {
        owner: "actor".into(),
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
        keys(step, &["op", field, "amount"], at)?;
        let id = ident(&step[field], &format!("{at}/{field}"))?;
        let key = format!("actor.{kind}.{id}");
        let known = if kind == "resource" {
            owned.resources.contains_key(&key)
        } else {
            owned.tracks.contains_key(&key)
        };
        if !known {
            return Err(format!("{at}/{field}: missing {kind} {id}"));
        }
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
    Err(format!("{at}: unsupported effect"))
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

fn procedure_costs(row: &Value, at: &str) -> Result<Vec<Cost>, String> {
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
        out.push(Cost {
            account: format!("actor.resource.{id}"),
            amount: Amount::Literal(amount),
        });
    }
    Ok(out)
}

fn amount_of(v: &Value, path: &str) -> Result<Amount, String> {
    if v.get("lit").is_some() {
        keys(v, &["lit", "type"], path)?;
        if v.get("type").is_some_and(|t| t != "number") {
            return Err(format!("{path}/type: expected a number"));
        }
        return Ok(Amount::Literal(whole(&v["lit"], &format!("{path}/lit"))?));
    }
    if let Some(name) = v.get("ref").and_then(Value::as_str) {
        keys(v, &["ref"], path)?;
        let (kind, id) = name
            .split_once('.')
            .ok_or_else(|| format!("{path}/ref: expected a reference"))?;
        if !atom(id) {
            return Err(format!("{path}/ref: expected a short name"));
        }
        let key = match kind {
            "resource" => format!("actor.resource.{id}"),
            "track" => format!("actor.track.{id}"),
            "value" => format!("settings.value.{id}"),
            _ => return Err(format!("{path}/ref: unsupported condition")),
        };
        return Ok(Amount::Read(key));
    }
    Err(format!("{path}: unsupported condition"))
}

fn parse_guard(value: &Value, at: &str) -> Result<Guard, String> {
    let path = format!("{at}/available");
    if value.get("after").is_some() {
        keys(value, &["after"], &path)?;
        let id = ident(&value["after"], &format!("{path}/after"))?;
        return Ok(Guard::After {
            procedure: format!("actor.procedure.{id}"),
        });
    }
    if value.get("fact").is_some() {
        keys(value, &["fact"], &path)?;
        let id = ident(&value["fact"], &format!("{path}/fact"))?;
        return Ok(Guard::Fact {
            fact: format!("actor.fact.{id}"),
        });
    }
    if let Some(op) = value.get("calc").and_then(Value::as_str) {
        keys(value, &["calc", "of"], &path)?;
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
            left: amount_of(&args[0], &format!("{path}/of/0"))?,
            right: amount_of(&args[1], &format!("{path}/of/1"))?,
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
    keys(presents, &["studio_book"], "/procedures/presents")?;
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
        against: Amount,
        capture: String,
        output: String,
    },
    Choice {
        name: String,
        prompt: String,
        options: Vec<OptionDraft>,
    },
    Branch {
        gate: String,
        then: Vec<Effect>,
        fail: Vec<Effect>,
    },
    Always(Vec<Effect>),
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
        return Ok(Amount::Read(format!("settings.value.{key}")));
    }
    keys(&roll["against"], &["lit"], &format!("{at}/against"))?;
    let target = whole(&roll["against"]["lit"], &format!("{at}/against/lit"))?;
    doc.rules.values.push(Field {
        owner: "actor".into(),
        id: id.into(),
        initial: TypedValue::Number(target),
    });
    Ok(Amount::Read(format!("actor.value.{id}")))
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
    let costs = procedure_costs(row, at)?;
    let available = match row.get("available") {
        None | Some(Value::Null) => None,
        Some(value) => Some(parse_guard(value, at)?),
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
                    ],
                    &path,
                )?;
                let capture = ident(&step["as"], &format!("{path}/as"))?;
                if step["count"] != json!({"lit": 1})
                    || step.get("source").is_some_and(|s| s != "Character")
                {
                    return Err(format!("{path}: expected one die for the acting character"));
                }
                let die = die_for(step, &path, id, doc, owned)?;
                if step.get("against").is_none() {
                    if steps.len() != 1 {
                        return Err(format!(
                            "{path}: a roll without a difficulty cannot carry other steps"
                        ));
                    }
                    bare_roll = Some(die);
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
                        "label",
                    ],
                    &path,
                )?;
                if step.get("participant").is_some_and(|p| p != "player") {
                    return Err(format!(
                        "{path}/participant: a GM ruling stays on the live desk"
                    ));
                }
                if step.get("type").is_some_and(|t| t != "boolean") {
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
                pieces.push(Piece::Choice {
                    name: name.into(),
                    prompt: prompt.into(),
                    options,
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
                } else {
                    return Err(format!("{path}/when: unsupported condition"));
                }
                cursor += 1;
            }
            "adjust" | "advance" | "condition" | "call" => {
                let effect = effect_one(step, &path, owned)?
                    .ok_or_else(|| format!("{path}: unsupported effect"))?;
                pieces.push(Piece::Always(vec![effect]));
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
                against,
                capture,
                output,
            } => typed.push(Step::Check {
                die: die.clone(),
                against: against.clone(),
                capture: capture.clone(),
                output: output.clone(),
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
            } => {
                let mut options = options.clone();
                if let Some(Piece::Branch { gate, then, fail }) = pieces.get(index + 1) {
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
                typed.push(Step::Choice {
                    seat: "actor.seat.player".into(),
                    prompt: prompt.clone(),
                    options: options
                        .into_iter()
                        .map(|option| ChoiceOption {
                            id: option.id,
                            label: option.label,
                            effects: option.effects,
                        })
                        .collect(),
                });
            }
            Piece::Branch { gate, then, fail } => {
                let known = typed
                    .iter()
                    .any(|step| matches!(step, Step::Check { output, .. } if output == gate));
                if !known {
                    return Err(format!("{at}/steps: unsupported condition {gate}"));
                }
                typed.push(Step::When {
                    output: gate.clone(),
                    pass: then.clone(),
                    fail: fail.clone(),
                });
            }
        }
        index += 1;
    }
    if typed.is_empty() {
        return Err(format!("{at}/steps: expected at least one step"));
    }
    if !typed.iter().any(|step| matches!(step, Step::Check { .. }))
        && row.get("outputs").is_some_and(|v| v != &json!([]))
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
            "revision",
            "procedures",
            "values",
            "resources",
            "tracks",
            "conditions",
            "instruments",
            "facts",
            "presents",
        ],
        "/procedures",
    )?;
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
                sources.insert(format!("actor.{kind}.{id}"), format!("{path}/initial"));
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
                keys(row, &["id", "label"], &path)?;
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
