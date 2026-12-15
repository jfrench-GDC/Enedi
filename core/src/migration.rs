//! Import the procedure section only. Never overwrite an original profile.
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

fn translate(row: &Value, at: &str, doc: &mut Ruleset) -> Result<(), String> {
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
        ],
        at,
    )?;
    let id = row["id"].as_str().ok_or_else(|| format!("{at}/id"))?;
    if row
        .get("inputs")
        .is_some_and(|x| x != &json!([]) && x != &json!([{"name":"actor","type":"entity"}]))
    {
        return Err(format!("{at}/inputs: expected only actor"));
    }
    if row.get("player_action").is_some_and(|v| v != true)
        || row
            .get("automation_level")
            .is_some_and(|v| v != "Automated")
    {
        return Err(format!("{at}: cannot infer an automated public entry"));
    }
    let steps = row["steps"]
        .as_array()
        .filter(|s| s.len() == 2)
        .ok_or_else(|| format!("{at}/steps: expected a roll and a comparison"))?;
    let roll = &steps[0];
    keys(
        roll,
        &["op", "as", "count", "sides", "against", "source"],
        &format!("{at}/steps/0"),
    )?;
    let capture = roll["as"]
        .as_str()
        .ok_or_else(|| format!("{at}/steps/0/as"))?;
    if roll["op"] != "roll"
        || roll["count"] != json!({"lit":1})
        || roll.get("source").is_some_and(|s| s != "Character")
    {
        return Err(format!(
            "{at}/steps/0: expected a single numeric character die"
        ));
    }
    let sides = roll["sides"]
        .as_i64()
        .filter(|v| (2..=1000).contains(v))
        .ok_or_else(|| format!("{at}/steps/0/sides"))?;
    let against = if let Some(name) = roll["against"]["ref"].as_str() {
        keys(&roll["against"], &["ref"], &format!("{at}/steps/0/against"))?;
        let key = name
            .strip_prefix("value.")
            .ok_or_else(|| format!("{at}/steps/0/against/ref: expected value reference"))?;
        if !doc
            .rules
            .values
            .iter()
            .any(|v| v.owner == "settings" && v.id == key)
        {
            return Err(format!("{at}/steps/0/against/ref: missing number {name}"));
        }
        Amount::Read(format!("settings.value.{key}"))
    } else {
        keys(&roll["against"], &["lit"], &format!("{at}/steps/0/against"))?;
        let target = roll["against"]["lit"]
            .as_i64()
            .ok_or_else(|| format!("{at}/steps/0/against/lit"))?;
        doc.rules.values.push(Field {
            owner: "actor".into(),
            id: id.into(),
            initial: TypedValue::Number(target),
        });
        Amount::Read(format!("actor.value.{id}"))
    };
    let output = steps[1]["name"]
        .as_str()
        .ok_or_else(|| format!("{at}/steps/1/name"))?;
    if steps[1]
        != json!({"op":"set","name":output,"type":"boolean","value":{"calc":"gte","of":[{"read":capture,"reading":"margin"},{"lit":0}]}})
        || row["outputs"] != json!([{"name":output,"type":"boolean"}])
    {
        return Err(format!(
            "{at}/steps/1: expected a declared boolean margin comparison"
        ));
    }
    let r = &mut doc.rules;
    r.dice.push(Die {
        owner: "actor".into(),
        id: id.into(),
        faces: (1..=sides)
            .map(|n| Face {
                value: FaceValue::Number(n),
                weight: 1,
            })
            .collect(),
    });
    let procedure = format!("actor.procedure.{id}");
    doc.presentation.labels.insert(
        procedure.clone(),
        row["label"].as_str().unwrap_or(id).into(),
    );
    r.procedures.push(Procedure {
        owner: "actor".into(),
        id: id.into(),
        access: Access::Player,
        automation_level: Automation::Automated,
        steps: vec![Step::Check {
            die: format!("actor.die.{id}"),
            against,
            capture: capture.into(),
            output: output.into(),
        }],
    });
    r.actions.push(Action {
        owner: "actor".into(),
        id: id.into(),
        procedure,
        seat: "actor.seat.player".into(),
    });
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
        &["version", "revision", "procedures", "values"],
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
    if let Some(values) = body.get("values") {
        let values = values
            .as_array()
            .ok_or("Expected an array at /procedures/values")?;
        draft.rules.owners.push(Owner {
            id: "settings".into(),
            scope: Scope::Global,
        });
        for (i, v) in values.iter().enumerate() {
            let path = format!("/procedures/values/{i}");
            keys(v, &["id", "label", "type", "initial"], &path)?;
            let id = v["id"].as_str().ok_or_else(|| format!("{path}/id"))?;
            if v["type"] != "number" {
                return Err(format!("{path}/type: expected number"));
            }
            let initial = v["initial"]
                .as_i64()
                .ok_or_else(|| format!("{path}/initial: expected integer"))?;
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
    for (i, row) in rows.iter().enumerate() {
        let path = format!("/procedures/procedures/{i}");
        translate(row, &path, &mut draft)?;
        let id = row["id"].as_str().unwrap();
        if row["steps"][0]["against"].get("lit").is_some() {
            sources.insert(
                format!("actor.value.{id}"),
                format!("{path}/steps/0/against/lit"),
            );
        }
        sources.insert(format!("actor.die.{id}"), format!("{path}/steps/0/sides"));
        sources.insert(format!("actor.procedure.{id}"), path);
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
