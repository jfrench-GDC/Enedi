//! Static checks for a version-1 procedure document.

use crate::catalogues;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

const TYPES: &[&str] = &[
    "number",
    "boolean",
    "entity",
    "collection",
    "roll",
    "card",
    "token",
    "condition",
];
const SCOPES: &[&str] = &[
    "procedure",
    "parent",
    "turn",
    "encounter",
    "session",
    "campaign",
];
const LIFETIMES: &[&str] = &["temporary", "retained", "persistent"];
const VISIBILITY: &[&str] = &["public", "owner", "selected", "gm"];
const OWNERS: &[&str] = &[
    "personal", "shared", "party", "opponent", "location", "global",
];
const TARGETS: &[&str] = &["self", "ally", "opponent", "object", "everyone", "random"];
const OPS: &[&str] = &[
    "roll",
    "read",
    "compare",
    "set",
    "adjust",
    "condition",
    "choice",
    "wait",
    "call",
    "repeat",
    "branch",
    "commit",
    "cancel",
    "draw",
    "shuffle",
    "move",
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
];
const MODES: &[&str] = &["sum", "highest", "lowest", "successes", "pool"];
const ROUNDS: &[&str] = &["floor", "ceil", "nearest", "zero"];
const CALCS: &[&str] = &[
    "add", "sub", "mul", "div", "half", "cap", "min", "max", "eq", "gt", "lt", "gte", "lte",
];
const READINGS: &[&str] = &[
    "highest",
    "lowest",
    "sum",
    "difference",
    "count",
    "successes",
    "margin",
    "faces",
    "hit",
    "width",
    "height",
];
const STEP_COMMON: &[&str] = &[
    "op",
    "as",
    "scope",
    "lifetime",
    "visibility",
    "label",
    "source",
    "version",
];
const DOC_KEYS: &[&str] = &[
    "version",
    "revision",
    "resources",
    "tracks",
    "conditions",
    "zones",
    "dice",
    "pools",
    "pool",
    "blows",
    "cards",
    "tokens",
    "procedures",
    "time",
    "ends",
    "events",
    "sheet",
    "presents",
    "facts",
    "values",
    "instruments",
];
const PROC_KEYS: &[&str] = &[
    "id",
    "label",
    "player_action",
    "automation_level",
    "inputs",
    "outputs",
    "actor",
    "available",
    "cost",
    "reads",
    "steps",
    "visibility",
    "group",
    "when",
    "sources",
];
const SHEET_NAMED: &[&str] = &[
    "field",
    "track",
    "skill",
    "action",
    "investigative",
    "modifier",
    "stat",
    "attribute",
];
const FAMILY_IGNORED: &[&str] = &[
    "difficulty",
    "again",
    "cancel_ones",
    "botch",
    "marginal_at",
    "complete_at",
    "exceptional_at",
    "success_at",
    "modifiers",
    "extra",
    "keep",
    "keep_n",
    "explode",
];
const DIFFICULTY_KEYS: &[&str] = &["dc", "difficulty", "ac", "target"];
const EXTERNAL_KEYS: &[&str] = &["domain", "allowed", "audience", "timeout", "continuation"];

/// Every static problem in a version-1 procedure document.
pub fn diagnose(document: &Value) -> Vec<Value> {
    let mut diags = Vec::new();
    let Some(map) = document.as_object() else {
        diags.push(diag("procedures", "a ruleset is a procedure document"));
        return diags;
    };
    unknown(map, "procedures", DOC_KEYS, &mut diags);
    if document.get("version") != Some(&json!(1)) {
        diags.push(diag("procedures.version", "version 1 is required"));
    }
    if text(document.get("revision")).trim().is_empty() {
        diags.push(diag(
            "procedures.revision",
            "a ruleset revision is required",
        ));
    }

    let mut resources: HashMap<String, Value> = HashMap::new();
    for (index, row) in document
        .get("resources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let path = format!("resources.{index}");
        let Some(row_map) = row.as_object() else {
            diags.push(diag(&path, "a resource needs an id"));
            continue;
        };
        unknown(
            row_map,
            &path,
            &[
                "id",
                "label",
                "min",
                "max",
                "initial",
                "owner",
                "sheet",
                "other_write",
            ],
            &mut diags,
        );
        let rid = ident(row.get("id"), &format!("{path}.id"), &mut diags);
        if resources.contains_key(&rid) {
            diags.push(diag(&path, "duplicate resource"));
        }
        resources.insert(rid, row.clone());
        let owner = row
            .get("owner")
            .and_then(Value::as_str)
            .unwrap_or("personal");
        if !OWNERS.contains(&owner) {
            diags.push(diag(&format!("{path}.owner"), "unknown ownership"));
        }
        let initial = row.get("initial").cloned().unwrap_or(json!(0));
        let maximum = row.get("max").cloned().unwrap_or_else(|| initial.clone());
        let minimum = row.get("min").cloned().unwrap_or(json!(0));
        if !is_int(&initial) || !is_int(&maximum) || !is_int(&minimum) {
            diags.push(diag(&path, "amounts are whole numbers"));
        } else if initial.as_i64() > maximum.as_i64()
            || initial.as_i64().unwrap_or(0) < minimum.as_i64().unwrap_or(0)
        {
            diags.push(diag(
                &format!("{path}.initial"),
                "the starting amount does not fit",
            ));
        }
        if let Some(flag) = row.get("other_write") {
            if !flag.is_boolean() || owner != "personal" {
                diags.push(diag(
                    &format!("{path}.other_write"),
                    "choose a personal resource and a boolean permission",
                ));
            }
        }
        sheet_binding(row.get("sheet"), &format!("{path}.sheet"), &mut diags);
        if row.get("sheet").is_some() && owner != "personal" {
            diags.push(diag(
                &format!("{path}.sheet"),
                "a sheet binding requires a personal resource",
            ));
        }
    }

    let mut tracks: HashMap<String, Value> = HashMap::new();
    for (index, row) in document
        .get("tracks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let path = format!("tracks.{index}");
        if row.get("id").is_some() && row.is_object() {
            let tid = ident(row.get("id"), &format!("{path}.id"), &mut diags);
            if tracks.contains_key(&tid) {
                diags.push(diag(&path, "duplicate track"));
            }
            tracks.insert(tid, row.clone());
            let lo = row.get("min").cloned().unwrap_or(json!(0));
            let start = row.get("initial").cloned().unwrap_or(json!(0));
            let hi = row.get("max");
            if !is_int(&lo)
                || !is_int(&start)
                || start.as_i64() < lo.as_i64()
                || hi.is_some_and(|value| !is_int(value) || start.as_i64() > value.as_i64())
            {
                diags.push(diag(&path, "check the starting value and track bounds"));
            }
        } else {
            diags.push(diag(&path, "a track needs an id"));
        }
    }

    let Some(procedures) = document.get("procedures").and_then(Value::as_array) else {
        diags.push(diag("procedures", "a ruleset needs a procedure"));
        return diags;
    };
    if procedures.is_empty() {
        diags.push(diag("procedures", "a ruleset needs a procedure"));
        return diags;
    }

    let mut by_id: HashMap<String, Value> = HashMap::new();
    let known: HashMap<String, Value> = procedures
        .iter()
        .filter(|row| row.get("id").is_some() && row.is_object())
        .map(|row| (text(row.get("id")), row.clone()))
        .collect();
    let mut calls: Vec<(String, Vec<(String, bool)>)> = Vec::new();
    for (index, proc) in procedures.iter().enumerate() {
        let mut path = format!("procedures.{index}");
        let Some(proc_map) = proc.as_object() else {
            diags.push(diag(&path, "a procedure is a document"));
            continue;
        };
        unknown(proc_map, &path, PROC_KEYS, &mut diags);
        if let Some(flag) = proc.get("player_action") {
            if !flag.is_boolean() {
                diags.push(diag(
                    &format!("{path}.player_action"),
                    "choose player action or internal call",
                ));
            }
        }
        let pid = ident(proc.get("id"), &format!("{path}.id"), &mut diags);
        path = format!(
            "procedures.{}",
            if pid.is_empty() {
                index.to_string()
            } else {
                pid.clone()
            }
        );
        if by_id.contains_key(&pid) {
            diags.push(diag(
                &format!("{path}.id"),
                "a procedure name is used twice",
            ));
        }
        by_id.insert(pid.clone(), proc.clone());
        if text(proc.get("label")).trim().is_empty() {
            diags.push(diag(&format!("{path}.label"), "a procedure needs a label"));
        }
        if let Some(level) = proc.get("automation_level") {
            let name = level.as_str().unwrap_or("");
            if !["automated", "assisted", "adjudicated", "manual"].contains(&name) {
                diags.push(diag(
                    &format!("{path}.automation_level"),
                    "automation is automated, assisted, adjudicated or manual",
                ));
            }
        }
        for field in ["group", "when"] {
            if proc.get(field).is_some_and(|value| !value.is_string()) {
                diags.push(diag(
                    &format!("{path}.{field}"),
                    &format!("a procedure {field} is text"),
                ));
            }
        }
        if proc.get("available").is_some_and(truthy) && contradicts(proc.get("available").unwrap())
        {
            diags.push(diag(
                &format!("{path}.available"),
                "these conditions contradict each other",
            ));
        }
        let mut env: HashMap<String, String> = HashMap::new();
        for inp in proc
            .get("inputs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if !inp.is_object() {
                diags.push(diag(
                    &format!("{path}.inputs"),
                    "an input needs a name and a type",
                ));
                continue;
            }
            let name = text(inp.get("name"));
            let mut kind = inp.get("type").and_then(Value::as_str).unwrap_or("");
            if !TYPES.contains(&kind) {
                diags.push(diag(
                    &format!(
                        "{path}.inputs.{}",
                        if name.is_empty() { "?" } else { &name }
                    ),
                    "unknown input type",
                ));
                kind = "number";
            }
            if inp
                .get("scope")
                .is_some_and(|value| !SCOPES.contains(&value.as_str().unwrap_or("")))
            {
                diags.push(diag(
                    &format!("{path}.inputs.{name}.scope"),
                    "unknown scope",
                ));
            }
            if inp
                .get("lifetime")
                .is_some_and(|value| !LIFETIMES.contains(&value.as_str().unwrap_or("")))
            {
                diags.push(diag(
                    &format!("{path}.inputs.{name}.lifetime"),
                    "unknown lifetime",
                ));
            }
            if inp
                .get("visibility")
                .is_some_and(|value| !VISIBILITY.contains(&value.as_str().unwrap_or("")))
            {
                diags.push(diag(
                    &format!("{path}.inputs.{name}.visibility"),
                    "unknown visibility",
                ));
            }
            env.insert(format!("input.{name}"), kind.to_string());
            env.insert(name, kind.to_string());
        }
        for read in proc
            .get("reads")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if read.get("name").is_some() {
                let name = text(read.get("name"));
                let kind = read
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("number")
                    .to_string();
                env.insert(format!("parent.{name}"), kind.clone());
                env.insert(name, kind);
            }
        }
        for rid in resources.keys() {
            env.insert(format!("resource.{rid}"), "number".into());
            env.insert(format!("aim.resource.{rid}"), "number".into());
        }
        for row in document
            .get("values")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if row.get("id").is_some() {
                let kind = match row.get("type").and_then(Value::as_str) {
                    Some("number") => "number",
                    Some("switch") => "boolean",
                    Some("list") => "collection",
                    Some("dice") => "entity",
                    Some("table") => "collection",
                    _ => "number",
                };
                env.insert(format!("value.{}", text(row.get("id"))), kind.into());
            }
        }
        for tid in tracks.keys() {
            env.insert(format!("track.{tid}"), "number".into());
        }
        if proc.get("player_action").is_some_and(truthy) {
            if let Some(guard) = proc.get("available") {
                if guard.as_object().is_some_and(|map| {
                    map.contains_key("calc") || map.contains_key("all") || map.contains_key("any")
                }) && value_type(guard, &env, &format!("{path}.available"), &mut diags)
                    != "boolean"
                {
                    diags.push(diag(
                        &format!("{path}.available"),
                        "a requirement must be boolean",
                    ));
                }
            }
        }
        for cost in proc
            .get("cost")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let cpath = format!("{path}.cost");
            let resource = cost.get("resource").and_then(Value::as_str).unwrap_or("");
            if !cost.is_object() || !resources.contains_key(resource) {
                diags.push(diag(
                    &cpath,
                    "the cost names a resource that does not exist",
                ));
                continue;
            }
            let amount = cost.get("amount").cloned().unwrap_or(json!(1));
            if !is_int(&amount) || amount.as_i64().unwrap_or(0) < 1 {
                diags.push(diag(
                    &format!("{cpath}.amount"),
                    "a cost is a positive amount",
                ));
            } else {
                let maximum = resources[resource]
                    .get("max")
                    .and_then(Value::as_i64)
                    .unwrap_or_else(|| amount.as_i64().unwrap_or(1));
                if amount.as_i64().unwrap_or(0) > maximum {
                    diags.push(diag(&cpath, "this cost can never be paid"));
                }
            }
        }
        let steps = proc.get("steps").and_then(Value::as_array);
        if steps.is_none_or(|rows| rows.is_empty()) {
            diags.push(diag(&format!("{path}.steps"), "a procedure has no steps"));
        }
        let mut assigned = HashSet::new();
        let mut proc_calls = Vec::new();
        walk_steps(
            steps.map(Vec::as_slice).unwrap_or(&[]),
            &mut env,
            &mut assigned,
            &mut proc_calls,
            &format!("{path}.steps"),
            &mut diags,
            &resources,
            &known,
        );
        for out in proc
            .get("outputs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if !out.is_object()
                || !TYPES.contains(&out.get("type").and_then(Value::as_str).unwrap_or(""))
            {
                diags.push(diag(
                    &format!("{path}.outputs"),
                    "an output needs a name and a type",
                ));
                continue;
            }
            let name = text(out.get("name"));
            if !assigned.contains(&name) && !env.contains_key(&name) {
                diags.push(diag(
                    &format!("{path}.outputs.{name}"),
                    "this output is never produced",
                ));
            } else if env.get(&name).is_some_and(|kind| {
                kind != out.get("type").and_then(Value::as_str).unwrap_or("")
                    && !(out.get("type").and_then(Value::as_str) == Some("number")
                        && kind == "boolean")
            }) && env.get(&name).map(String::as_str)
                != out.get("type").and_then(Value::as_str)
            {
                diags.push(diag(
                    &format!("{path}.outputs.{name}"),
                    &format!(
                        "this output is {}, and the procedure says {}",
                        env.get(&name).map(String::as_str).unwrap_or(""),
                        out.get("type").and_then(Value::as_str).unwrap_or("")
                    ),
                ));
            }
        }
        calls.push((pid, proc_calls));
    }
    cycles(&calls, &mut diags);
    diags
}

#[allow(clippy::too_many_arguments)]
fn walk_steps(
    steps: &[Value],
    env: &mut HashMap<String, String>,
    assigned: &mut HashSet<String>,
    calls: &mut Vec<(String, bool)>,
    path: &str,
    diags: &mut Vec<Value>,
    resources: &HashMap<String, Value>,
    procedures: &HashMap<String, Value>,
) {
    for (index, step) in steps.iter().enumerate() {
        let at = format!("{path}.{index}");
        let Some(op) = step.get("op").and_then(Value::as_str) else {
            diags.push(diag(&format!("{at}.op"), "unknown operation"));
            continue;
        };
        if !OPS.contains(&op) {
            diags.push(diag(&format!("{at}.op"), "unknown operation"));
            continue;
        }
        if let Some(map) = step.as_object() {
            unknown(map, &at, step_keys(op), diags);
        }
        match op {
            "roll" => {
                let count = step.get("count").cloned().unwrap_or(json!({"lit": 1}));
                value_type(&count, env, &format!("{at}.count"), diags);
                if let Some(mode) = step.get("mode").and_then(Value::as_str) {
                    let instrument = step.get("instrument").and_then(Value::as_str).unwrap_or("");
                    if !MODES.contains(&mode)
                        && instrument != catalogues::procedure_storyteller_instrument()
                        && instrument != "family"
                    {
                        diags.push(diag(&format!("{at}.mode"), "unknown die reading"));
                    }
                }
                if step.get("instrument").and_then(Value::as_str) == Some("family") {
                    if text(step.get("family")).trim().is_empty()
                        || text(step.get("call")).trim().is_empty()
                    {
                        diags.push(diag(&at, "a family roll names its ruleset and its call"));
                    }
                    match step.get("with") {
                        Some(Value::Object(passed)) => {
                            for (key, node) in passed {
                                value_type(node, env, &format!("{at}.with.{key}"), diags);
                            }
                        }
                        Some(_) => {
                            diags.push(diag(
                                &format!("{at}.with"),
                                "a family roll passes named values",
                            ));
                        }
                        None => {}
                    }
                    for key in FAMILY_IGNORED {
                        if step.get(*key).is_some() {
                            diags.push(diag(
                                &format!("{at}.{key}"),
                                &format!("ignored argument {key}"),
                            ));
                        }
                    }
                    let named = step.get("with").and_then(Value::as_object);
                    if step.get("against").is_some()
                        && !DIFFICULTY_KEYS
                            .iter()
                            .any(|key| named.is_some_and(|map| map.contains_key(*key)))
                    {
                        diags.push(diag(&format!("{at}.against"), "ignored argument against"));
                    }
                }
                let name = text(step.get("as"));
                if name.is_empty() {
                    diags.push(diag(&format!("{at}.as"), "a roll needs a name"));
                } else {
                    env.insert(name.clone(), "roll".into());
                    assigned.insert(name);
                }
                for (mod_index, modifier) in step
                    .get("modifiers")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .enumerate()
                {
                    if modifier.is_object() {
                        value_type(
                            modifier.get("value").unwrap_or(&Value::Null),
                            env,
                            &format!("{at}.modifiers.{mod_index}"),
                            diags,
                        );
                    }
                }
                if let Some(against) = step.get("against") {
                    value_type(against, env, &format!("{at}.against"), diags);
                }
            }
            "set" => {
                let kind = if let Some(declared) = step.get("type").and_then(Value::as_str) {
                    declared.to_string()
                } else {
                    value_type(
                        step.get("value").unwrap_or(&Value::Null),
                        env,
                        &format!("{at}.value"),
                        diags,
                    )
                };
                if step.get("type").is_some()
                    && !TYPES.contains(&step.get("type").and_then(Value::as_str).unwrap_or(""))
                {
                    diags.push(diag(&format!("{at}.type"), "unknown value type"));
                } else {
                    value_type(
                        step.get("value").unwrap_or(&Value::Null),
                        env,
                        &format!("{at}.value"),
                        diags,
                    );
                }
                let name = {
                    let named = text(step.get("name"));
                    if named.is_empty() {
                        text(step.get("as"))
                    } else {
                        named
                    }
                };
                if !name.is_empty() {
                    env.insert(
                        name.clone(),
                        if TYPES.contains(&kind.as_str()) {
                            kind
                        } else {
                            "number".into()
                        },
                    );
                    assigned.insert(name);
                }
            }
            "read" => {
                value_type(
                    &json!({"read": step.get("roll"), "reading": step.get("reading").cloned().unwrap_or(json!("sum"))}),
                    env,
                    &at,
                    diags,
                );
                if step.get("as").is_some() {
                    let name = text(step.get("as"));
                    env.insert(name.clone(), "number".into());
                    assigned.insert(name);
                }
            }
            "compare" => {
                let left = value_type(
                    step.get("left").unwrap_or(&Value::Null),
                    env,
                    &format!("{at}.left"),
                    diags,
                );
                let right = value_type(
                    step.get("right").unwrap_or(&Value::Null),
                    env,
                    &format!("{at}.right"),
                    diags,
                );
                if left != right {
                    diags.push(diag(&at, "the two sides are different kinds of value"));
                }
                if step.get("as").is_some() {
                    let name = text(step.get("as"));
                    env.insert(name.clone(), "number".into());
                    assigned.insert(name);
                }
            }
            "choice" => {
                if let Some(external) = step.get("external") {
                    if !external.is_object() {
                        diags.push(diag(
                            &format!("{at}.external"),
                            "an external decision is typed",
                        ));
                    } else if let Some(map) = external.as_object() {
                        unknown(map, &format!("{at}.external"), EXTERNAL_KEYS, diags);
                        if external.get("domain").is_some()
                            && !declared_domain(external.get("domain"))
                        {
                            diags.push(diag(
                                &format!("{at}.external.domain"),
                                "a domain is a declared set of answers",
                            ));
                        }
                        if !answer_space(step) {
                            diags.push(diag(
                                &format!("{at}.external"),
                                "an external decision names allowed results or a declared domain",
                            ));
                        }
                    }
                } else if step
                    .get("options")
                    .and_then(Value::as_array)
                    .is_none_or(|rows| rows.is_empty())
                {
                    diags.push(diag(&format!("{at}.options"), "a choice needs options"));
                }
                let kind = step
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("boolean");
                if !TYPES.contains(&kind) {
                    diags.push(diag(&format!("{at}.type"), "unknown value type"));
                }
                if step.get("as").is_some() {
                    let name = text(step.get("as"));
                    env.insert(name.clone(), kind.to_string());
                    assigned.insert(name);
                }
            }
            "call" => {
                let callee = text(step.get("procedure"));
                calls.push((callee.clone(), step.get("max_depth").is_some()));
                if callee.is_empty() {
                    diags.push(diag(
                        &format!("{at}.procedure"),
                        "name the procedure to run",
                    ));
                }
                let inputs = step.get("inputs");
                if inputs.is_some_and(|value| !value.is_object()) {
                    diags.push(diag(&format!("{at}.inputs"), "inputs are named values"));
                } else if let Some(map) = inputs.and_then(Value::as_object) {
                    for (key, value) in map {
                        value_type(value, env, &format!("{at}.inputs.{key}"), diags);
                    }
                }
                if let Some(callee_proc) = procedures.get(&callee) {
                    let mapped = inputs.and_then(Value::as_object);
                    for spec in callee_proc
                        .get("inputs")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        if let Some(name) = spec.get("name").and_then(Value::as_str) {
                            if mapped.is_none_or(|map| !map.contains_key(name)) {
                                diags.push(diag(
                                    &format!("{at}.inputs.{name}"),
                                    &format!("map the input {name}"),
                                ));
                            }
                        }
                    }
                    for out in callee_proc
                        .get("outputs")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                    {
                        if out.get("name").is_some() {
                            let produced = text(out.get("name"));
                            env.insert(
                                produced.clone(),
                                out.get("type")
                                    .and_then(Value::as_str)
                                    .unwrap_or("number")
                                    .to_string(),
                            );
                            assigned.insert(produced);
                        }
                    }
                    if step.get("as").is_some() {
                        let name = text(step.get("as"));
                        env.insert(name.clone(), "number".into());
                        assigned.insert(name);
                    }
                }
                if let Some(depth) = step.get("max_depth") {
                    if !is_int(depth) || !(1..=32).contains(&depth.as_i64().unwrap_or(0)) {
                        diags.push(diag(&format!("{at}.max_depth"), "depth is from 1 to 32"));
                    }
                }
            }
            "repeat" => {
                let max = step.get("max");
                if max.is_none_or(|value| {
                    !is_int(value) || !(1..=32).contains(&value.as_i64().unwrap_or(0))
                }) {
                    diags.push(diag(
                        &format!("{at}.max"),
                        "repetition needs a bound from 1 to 32",
                    ));
                }
                if let Some(stop) = step.get("stop_when") {
                    value_type(stop, env, &format!("{at}.stop_when"), diags);
                }
                if let Some(over) = step.get("over") {
                    let kind = value_type(over, env, &format!("{at}.over"), diags);
                    if kind != "collection" {
                        diags.push(diag(&format!("{at}.over"), "repeat over a collection"));
                    }
                    if step.get("as").is_some() {
                        let name = text(step.get("as"));
                        env.insert(name.clone(), "entity".into());
                        assigned.insert(name);
                    }
                }
                walk_steps(
                    step.get("steps")
                        .and_then(Value::as_array)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]),
                    env,
                    assigned,
                    calls,
                    &format!("{at}.steps"),
                    diags,
                    resources,
                    procedures,
                );
            }
            "branch" => {
                let when = step.get("when");
                if when.is_none_or(|value| !value.is_object() || value.get("fact").is_none()) {
                    value_type(
                        when.unwrap_or(&Value::Null),
                        env,
                        &format!("{at}.when"),
                        diags,
                    );
                }
                if when.is_some_and(|value| value.get("lit") == Some(&json!(false)))
                    && step.get("then").is_some_and(truthy)
                {
                    diags.push(diag(&format!("{at}.then"), "this branch can never run"));
                }
                if when.is_some_and(|value| value.get("lit") == Some(&json!(true)))
                    && step.get("else").is_some_and(truthy)
                {
                    diags.push(diag(&format!("{at}.else"), "this branch can never run"));
                }
                walk_steps(
                    step.get("then")
                        .and_then(Value::as_array)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]),
                    env,
                    assigned,
                    calls,
                    &format!("{at}.then"),
                    diags,
                    resources,
                    procedures,
                );
                walk_steps(
                    step.get("else")
                        .and_then(Value::as_array)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]),
                    env,
                    assigned,
                    calls,
                    &format!("{at}.else"),
                    diags,
                    resources,
                    procedures,
                );
            }
            "adjust" | "advance" => {
                if step.get("target").and_then(Value::as_str) == Some("other") {
                    let target = step
                        .get("resource")
                        .and_then(Value::as_str)
                        .and_then(|id| resources.get(id));
                    if op != "adjust"
                        || step.get("track").is_some()
                        || target.and_then(|row| row.get("owner").and_then(Value::as_str))
                            != Some("personal")
                        || target.and_then(|row| row.get("other_write")) != Some(&json!(true))
                    {
                        diags.push(diag(
                            &format!("{at}.target"),
                            "allow another seat to write this personal resource",
                        ));
                    }
                }
                if op == "advance" && step.get("track").is_none() {
                    diags.push(diag(&format!("{at}.track"), "choose a track"));
                }
                if let Some(track) = step.get("track").and_then(Value::as_str) {
                    if !env.contains_key(&format!("track.{track}")) {
                        diags.push(diag(
                            &format!("{at}.track"),
                            &format!("missing reference {track}"),
                        ));
                    }
                }
                if let Some(resource) = step.get("resource").and_then(Value::as_str) {
                    if !resources.contains_key(resource) {
                        diags.push(diag(
                            &format!("{at}.resource"),
                            &format!("missing reference {resource}"),
                        ));
                    }
                }
                if step.get("amount").is_some()
                    && !(op == "advance" && step.get("amount").is_some_and(is_int))
                {
                    value_type(
                        step.get("amount").unwrap(),
                        env,
                        &format!("{at}.amount"),
                        diags,
                    );
                }
            }
            "reroll" => {
                value_type(
                    &json!({"read": step.get("roll"), "reading": "sum"}),
                    env,
                    &at,
                    diags,
                );
            }
            "target" => {
                if !TARGETS.contains(&step.get("who").and_then(Value::as_str).unwrap_or("")) {
                    diags.push(diag(&format!("{at}.who"), "unknown target"));
                }
                if step.get("as").is_some() {
                    let name = text(step.get("as"));
                    env.insert(
                        name.clone(),
                        if step.get("who").and_then(Value::as_str) == Some("everyone") {
                            "collection".into()
                        } else {
                            "entity".into()
                        },
                    );
                    assigned.insert(name);
                }
            }
            "wait" => {
                let kind = step.get("kind").and_then(Value::as_str).unwrap_or("");
                if !["reaction", "participant", "choice", "before", "after"].contains(&kind) {
                    diags.push(diag(
                        &format!("{at}.kind"),
                        "a wait is a choice, a participant, a reaction, or a before or after window",
                    ));
                }
                if step.get("procedure").is_some() {
                    calls.push((text(step.get("procedure")), true));
                }
            }
            _ => {}
        }
    }
}

fn cycles(calls: &[(String, Vec<(String, bool)>)], diags: &mut Vec<Value>) {
    let map: HashMap<_, _> = calls.iter().cloned().collect();
    let mut visiting = HashSet::new();
    let mut done = HashSet::new();
    fn walk(
        pid: &str,
        map: &HashMap<String, Vec<(String, bool)>>,
        visiting: &mut HashSet<String>,
        done: &mut HashSet<String>,
        diags: &mut Vec<Value>,
    ) {
        if done.contains(pid) || !map.contains_key(pid) {
            return;
        }
        if visiting.contains(pid) {
            return;
        }
        visiting.insert(pid.to_string());
        for (callee, bounded) in map.get(pid).into_iter().flatten() {
            if callee.is_empty() {
                continue;
            }
            if !map.contains_key(callee) {
                diags.push(diag(
                    &format!("procedures.{pid}"),
                    &format!("missing reference {callee}"),
                ));
                continue;
            }
            if visiting.contains(callee) && !bounded {
                diags.push(diag(
                    &format!("procedures.{pid}"),
                    &format!("{pid} calls {callee} with no depth bound"),
                ));
            } else if !done.contains(callee) {
                walk(callee, map, visiting, done, diags);
            }
        }
        visiting.remove(pid);
        done.insert(pid.to_string());
    }
    for (pid, _) in calls {
        walk(pid, &map, &mut visiting, &mut done, diags);
    }
}

fn value_type(
    node: &Value,
    env: &HashMap<String, String>,
    path: &str,
    diags: &mut Vec<Value>,
) -> String {
    let Some(map) = node.as_object() else {
        diags.push(diag(
            path,
            "a value is a literal, a reference, a reading, or arithmetic",
        ));
        return "number".into();
    };
    if let Some(lit) = map.get("lit") {
        let declared = map.get("type").and_then(Value::as_str);
        if declared.is_some_and(|kind| !TYPES.contains(&kind)) {
            diags.push(diag(&format!("{path}.type"), "unknown value type"));
        }
        if let Some(kind) = declared {
            return kind.to_string();
        }
        if lit.is_boolean() {
            return "boolean".into();
        }
        if is_int(lit) || lit.is_f64() {
            return "number".into();
        }
        if lit.is_string() {
            return "entity".into();
        }
        if lit.is_array() {
            return "collection".into();
        }
        diags.push(diag(path, "this literal needs a type"));
        return "number".into();
    }
    if let Some(name) = map.get("ref").map(|value| text(Some(value))) {
        if !env.contains_key(&name) {
            diags.push(diag(path, &format!("missing reference {name}")));
            return "number".into();
        }
        return env[&name].clone();
    }
    if map.contains_key("read") {
        let roll = text(map.get("read"));
        let have = env.get(&roll);
        if have.map(String::as_str) != Some("roll")
            && !have.is_some_and(|kind| kind.starts_with("roll"))
        {
            if !env.contains_key(&roll) {
                diags.push(diag(path, &format!("missing reference {roll}")));
            } else if !matches!(have.map(String::as_str), Some("roll" | "card" | "token")) {
                diags.push(diag(path, &format!("{roll} is not a captured result")));
            }
        }
        let reading = map.get("reading").and_then(Value::as_str).unwrap_or("sum");
        if !READINGS.contains(&reading) {
            diags.push(diag(&format!("{path}.reading"), "unknown reading"));
        }
        return if reading == "faces" {
            "collection".into()
        } else {
            "number".into()
        };
    }
    if map.contains_key("all") || map.contains_key("any") {
        let key = if map.contains_key("all") {
            "all"
        } else {
            "any"
        };
        match map.get(key).and_then(Value::as_array) {
            Some(parts) if !parts.is_empty() => {
                for (index, part) in parts.iter().enumerate() {
                    let kind = value_type(part, env, &format!("{path}.{key}.{index}"), diags);
                    if kind != "boolean" {
                        diags.push(diag(
                            &format!("{path}.{key}.{index}"),
                            "a requirement must be boolean",
                        ));
                    }
                }
            }
            _ => diags.push(diag(
                &format!("{path}.{key}"),
                "a requirement needs a condition",
            )),
        }
        return "boolean".into();
    }
    if map.contains_key("calc") {
        let op = map.get("calc").and_then(Value::as_str).unwrap_or("");
        if !CALCS.contains(&op) {
            diags.push(diag(&format!("{path}.calc"), "unknown arithmetic"));
        }
        match map.get("of").and_then(Value::as_array) {
            Some(args) if !args.is_empty() => {
                for (index, arg) in args.iter().enumerate() {
                    let kind = value_type(arg, env, &format!("{path}.of.{index}"), diags);
                    if ["eq", "gt", "lt", "gte", "lte"].contains(&op) {
                        continue;
                    }
                    if kind != "number" {
                        diags.push(diag(
                            &format!("{path}.of.{index}"),
                            "arithmetic takes numbers",
                        ));
                    }
                }
            }
            _ => diags.push(diag(&format!("{path}.of"), "arithmetic needs a value")),
        }
        if let Some(rounding) = map.get("round").and_then(Value::as_str) {
            if !ROUNDS.contains(&rounding) {
                diags.push(diag(
                    &format!("{path}.round"),
                    "rounding is floor, ceil, nearest, or zero",
                ));
            }
        }
        return if ["eq", "gt", "lt", "gte", "lte"].contains(&op) {
            "boolean".into()
        } else {
            "number".into()
        };
    }
    if map.contains_key("not") || map.contains_key("fact") || map.contains_key("below") {
        return "boolean".into();
    }
    diags.push(diag(
        path,
        "a value is a literal, a reference, a reading, or arithmetic",
    ));
    "number".into()
}

fn contradicts(node: &Value) -> bool {
    let mut found = Vec::new();
    facts(node, true, &mut found);
    let yes: HashSet<_> = found
        .iter()
        .filter(|(_, sign)| *sign)
        .map(|(name, _)| name.clone())
        .collect();
    let no: HashSet<_> = found
        .iter()
        .filter(|(_, sign)| !*sign)
        .map(|(name, _)| name.clone())
        .collect();
    yes.intersection(&no).next().is_some()
}

fn facts(node: &Value, sign: bool, found: &mut Vec<(String, bool)>) {
    let Some(map) = node.as_object() else {
        return;
    };
    if let Some(parts) = map.get("all").and_then(Value::as_array) {
        for part in parts {
            facts(part, sign, found);
        }
    } else if let Some(parts) = map.get("any").and_then(Value::as_array) {
        for part in parts {
            facts(part, sign, found);
        }
    } else if let Some(inner) = map.get("not") {
        facts(inner, !sign, found);
    } else if map.contains_key("fact") {
        found.push((text(map.get("fact")), sign));
    }
}

fn declared_domain(domain: Option<&Value>) -> bool {
    let Some(domain) = domain else {
        return false;
    };
    if domain.as_str() == Some("integer") {
        return true;
    }
    let Some(map) = domain.as_object() else {
        return false;
    };
    if map.get("type").and_then(Value::as_str) != Some("integer") {
        return false;
    }
    if map
        .keys()
        .any(|key| !["type", "min", "max"].contains(&key.as_str()))
    {
        return false;
    }
    if map.get("min").is_some_and(|value| !is_int(value)) {
        return false;
    }
    if map.get("max").is_some_and(|value| !is_int(value)) {
        return false;
    }
    true
}

fn answer_space(step: &Value) -> bool {
    if step
        .get("options")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty())
    {
        return true;
    }
    let Some(external) = step.get("external").and_then(Value::as_object) else {
        return false;
    };
    if external
        .get("allowed")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty())
    {
        return true;
    }
    declared_domain(external.get("domain"))
}

fn sheet_binding(sheet: Option<&Value>, path: &str, diags: &mut Vec<Value>) {
    let Some(sheet) = sheet else {
        return;
    };
    let Some(map) = sheet.as_object() else {
        diags.push(diag(path, "sheet needs one binding"));
        return;
    };
    if map.len() != 1 {
        diags.push(diag(path, "sheet needs one binding"));
        return;
    }
    let (kind, value) = map.iter().next().unwrap();
    if SHEET_NAMED.contains(&kind.as_str()) {
        if value.as_str().is_none_or(|text| text.trim().is_empty()) {
            diags.push(diag(path, "sheet needs a named field"));
        }
        return;
    }
    if catalogues::procedure_sheet_flags().contains(&kind.as_str()) {
        if value != &json!(true) {
            diags.push(diag(path, "sheet flag must be true"));
        }
        return;
    }
    diags.push(diag(path, "unknown sheet binding"));
}

fn step_keys(op: &str) -> &'static [&'static str] {
    match op {
        "roll" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "count",
            "sides",
            "mode",
            "instrument",
            "difficulty",
            "again",
            "cancel_ones",
            "botch",
            "marginal_at",
            "complete_at",
            "exceptional_at",
            "success_at",
            "modifiers",
            "against",
            "extra",
            "keep",
            "keep_n",
            "explode",
            "zero",
            "family",
            "call",
            "with",
        ],
        "read" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "roll",
            "reading",
            "at",
        ],
        "compare" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "left",
            "right",
            "lower_wins",
        ],
        "set" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "name",
            "value",
            "type",
        ],
        "adjust" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "resource",
            "track",
            "amount",
            "set",
            "target",
        ],
        "condition" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "id",
            "target",
            "duration",
            "remove",
        ],
        "choice" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "options",
            "type",
            "participant",
            "prompt",
            "external",
        ],
        "wait" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "kind",
            "procedure",
            "optional",
            "prompt",
        ],
        "call" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "procedure",
            "inputs",
            "max_depth",
        ],
        "repeat" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "max",
            "steps",
            "stop_when",
            "over",
        ],
        "branch" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "when",
            "then",
            "else",
        ],
        "commit" => STEP_COMMON,
        "cancel" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "refund",
            "stop",
        ],
        "draw" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "from",
            "to",
            "count",
            "reshuffle_from",
        ],
        "shuffle" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "zone",
            "into",
        ],
        "move" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "card",
            "from",
            "to",
        ],
        "face" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "die",
            "index",
            "attribute",
            "resource",
        ],
        "pool" => STEP_COMMON,
        "react" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "die",
            "blow",
            "attribute",
            "cost",
            "defence",
        ],
        "strike" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "attribute",
            "damage",
            "ac",
            "sides",
            "cost",
            "auto_hit",
            "auto_miss",
        ],
        "reveal" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "card",
            "zone",
        ],
        "search" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "zone",
            "card",
        ],
        "exchange" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "left",
            "right",
        ],
        "exhaust" | "ready" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "card",
        ],
        "token_draw" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "from",
            "reveal",
        ],
        "token_transfer" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "token",
            "to",
        ],
        "token_face" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "token",
            "face",
        ],
        "token_return" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "token",
            "to",
        ],
        "effect" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "id",
            "priority",
            "while",
            "listen",
            "resource",
            "add",
            "duration",
            "when_other",
            "owner",
            "on_expire",
        ],
        "emit" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "event",
            "for",
            "payload",
        ],
        "end" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "outcome",
        ],
        "advance" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "track",
            "amount",
        ],
        "unlock" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "ability",
            "target",
        ],
        "target" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "who",
            "of",
        ],
        "reroll" => &[
            "op",
            "as",
            "scope",
            "lifetime",
            "visibility",
            "label",
            "source",
            "version",
            "roll",
            "count",
            "indices",
            "success_at",
            "sides",
        ],
        _ => STEP_COMMON,
    }
}

fn unknown(row: &Map<String, Value>, path: &str, allowed: &[&str], diags: &mut Vec<Value>) {
    for key in row.keys() {
        if !allowed.contains(&key.as_str()) {
            diags.push(diag(
                &format!("{path}.{key}"),
                &format!("unknown field {key}"),
            ));
        }
    }
}

fn ident(value: Option<&Value>, path: &str, diags: &mut Vec<Value>) -> String {
    let text = match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string().trim_matches('"').to_string(),
    };
    let text = text.trim().to_string();
    if text.is_empty() || text.len() > 64 || text.chars().any(char::is_whitespace) {
        diags.push(diag(path, "needs a short name with no spaces"));
    }
    text
}

fn is_int(value: &Value) -> bool {
    value.as_i64().is_some() || value.as_u64().is_some()
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(rows) => !rows.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn diag(path: &str, message: &str) -> Value {
    json!({"path": path, "message": message, "severity": "error"})
}
