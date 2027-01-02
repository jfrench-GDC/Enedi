//! Static checks for a version-1 procedure document.
//!
//! The messages name the control that owns the fault. Import and compile call
//! this before they treat a document as runnable.

use crate::diagnostic::{Diagnostic, INVALID};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const ONE_OF_EACH: &str = "only numbers the sheet has one of for each name can be read by name";
/// The most a player can be asked to write in one answer.
const WORDS: i64 = 500;
const TYPES: &[&str] = &[
    "number",
    "boolean",
    "entity",
    "collection",
    "roll",
    "card",
    "token",
    "condition",
    "text",
    "face",
];
pub(crate) const SCOPES: &[&str] = &[
    "procedure",
    "parent",
    "turn",
    "seat",
    "encounter",
    "session",
    "campaign",
];
const LIFETIMES: &[&str] = &["temporary", "retained", "persistent"];
const VISIBILITY: &[&str] = &["public", "owner", "selected", "gm"];
pub(crate) const OWNERS: &[&str] = &[
    "personal", "shared", "party", "opponent", "location", "global",
];
pub(crate) const TARGETS: &[&str] = &["self", "ally", "opponent", "object", "everyone", "random"];
pub const OPS: &[&str] = &[
    "roll",
    "read",
    "compare",
    "set",
    "adjust",
    "condition",
    "choice",
    "unseal",
    "each_answer",
    "auction",
    "tally",
    "trade",
    "collect",
    "challenge",
    "prove",
    "stake",
    "share_out",
    "obey",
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
    "send",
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
const MODES: &[&str] = &["sum", "highest", "lowest", "successes", "pool"];
const ROUNDS: &[&str] = &["floor", "ceil", "nearest", "even", "zero"];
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
    "symbols",
];
const PILE_READINGS: &[&str] = &["count", "digest", "icons", "ungrounded"];
const DOC_KEYS: &[&str] = &[
    "version",
    "binding_version",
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
    "journeys",
    "turns",
    "boards",
    "scoring",
    "setup",
    "table",
    "derived",
    "modifiers",
    "pots",
    "tricks",
    "groups",
    "climbs",
    "layouts",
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
    "target",
    "responds",
    "whole",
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
const SHEET_NAMED: &[&str] = &[
    "field",
    "track",
    "skill",
    "action",
    "investigative",
    "modifier",
    "stat",
    "attribute",
    "entry",
];
const SHEET_FLAGS: &[&str] = &[
    "fate_points",
    "stress",
    "retrieve_bonus",
    "hp",
    "max_hp",
    "surges",
    "hit_dice",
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

/// A number source that is missing, unknown or supplied twice.
pub fn input_sources(document: &Value) -> Vec<Diagnostic> {
    use crate::input_sources::{explicit, faults, Place};
    if document.get("binding_version").is_some() && !explicit(document) {
        return vec![diag(
            "procedures.binding_version",
            "unsupported binding version",
        )];
    }
    faults(document)
        .iter()
        .map(|fault| {
            let id = document["procedures"][fault.row]["id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .map_or_else(|| fault.row.to_string(), str::to_string);
            let place = match &fault.place {
                Place::Input { name, .. } if name.is_empty() => "inputs.?.source".into(),
                Place::Input { name, .. } => format!("inputs.{name}.source"),
                Place::Call { name } => format!("steps.inputs.{name}"),
            };
            diag(&format!("procedures.{id}.{place}"), &fault.message)
        })
        .collect()
}

/// Every static problem in a procedure document.
pub fn diagnose(document: &Value) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let Some(object) = document.as_object() else {
        diags.push(diag("procedures", "a ruleset is a procedure document"));
        return diags;
    };
    unknown(object, "procedures", DOC_KEYS, &mut diags);
    if document.get("version").and_then(Value::as_i64) != Some(1) {
        diags.push(diag("procedures.version", "version 1 is required"));
    }
    if document
        .get("revision")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|revision| !revision.is_empty())
        .is_none()
    {
        diags.push(diag(
            "procedures.revision",
            "a ruleset revision is required",
        ));
    }

    diags.extend(input_sources(document));

    let mut resources: BTreeMap<String, &Value> = BTreeMap::new();
    for (index, row) in rows(document, "resources").iter().enumerate() {
        let path = format!("resources.{index}");
        let Some(map) = row.as_object() else {
            diags.push(diag(&path, "a resource needs an id"));
            continue;
        };
        unknown(
            map,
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
                "type",
                "visibility",
                "missing",
                "read",
                "aside",
                "each",
                "out_at",
            ],
            &mut diags,
        );
        let rid = ident(row.get("id"), &format!("{path}.id"), &mut diags);
        if resources.contains_key(&rid) {
            diags.push(diag(&path, "duplicate resource"));
        }
        resources.insert(rid, row);
        let owner = row
            .get("owner")
            .and_then(Value::as_str)
            .unwrap_or("personal");
        if !OWNERS.contains(&owner) {
            diags.push(diag(&format!("{path}.owner"), "unknown ownership"));
        }
        if row.get("type").is_some_and(|value| value != "number") {
            diags.push(diag(&format!("{path}.type"), "expected a number"));
        }
        if row.get("aside").is_some_and(|value| !value.is_boolean()) {
            diags.push(diag(&format!("{path}.aside"), "expected true or false"));
        }
        if row.get("each").is_some_and(|value| !value.is_boolean()) {
            diags.push(diag(&format!("{path}.each"), "expected true or false"));
        }
        if let Some(out_at) = row.get("out_at") {
            let (low, high) = (
                row["min"].as_i64().unwrap_or(0),
                row["max"].as_i64().unwrap_or(0),
            );
            if !out_at.as_i64().is_some_and(|at| low <= at && at <= high) {
                diags.push(diag(
                    &format!("{path}.out_at"),
                    "choose a number between the minimum and the maximum",
                ));
            }
        }
        // Without a part of the sheet, play alone fills these in.
        if row["each"] == true && !row["sheet"].is_null() && !row["sheet"]["entry"].is_string() {
            diags.push(diag(
                &format!("{path}.sheet"),
                "choose the part of the sheet that holds these numbers",
            ));
        }
        if let Some(visibility) = row.get("visibility") {
            if !matches!(visibility.as_str(), Some("public" | "owner" | "gm")) {
                diags.push(diag(
                    &format!("{path}.visibility"),
                    "choose everyone, this character, or the GM",
                ));
            }
        }
        let initial = row.get("initial").cloned().unwrap_or(Value::from(0));
        let maximum = row.get("max").cloned().unwrap_or_else(|| initial.clone());
        let minimum = row.get("min").cloned().unwrap_or(Value::from(0));
        if !is_int(&initial) || !is_int(&maximum) || !is_int(&minimum) {
            diags.push(diag(&path, "amounts are whole numbers"));
        } else if initial.as_i64() > maximum.as_i64()
            || initial.as_i64() < Some(minimum.as_i64().unwrap_or(0))
        {
            diags.push(diag(
                &format!("{path}.initial"),
                "the starting amount does not fit",
            ));
        }
        if let Some(flag) = row.get("other_write") {
            if !flag.is_boolean() || (flag == &Value::Bool(true) && owner != "personal") {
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
        if let Some(missing) = row.get("missing") {
            if !matches!(missing.as_str(), Some("optional" | "required")) {
                diags.push(diag(
                    &format!("{path}.missing"),
                    "keep the starting value or require the sheet",
                ));
            }
        }
        if let Some(read) = row.get("read") {
            if !matches!(read.as_str(), Some("seed" | "execution" | "linked")) {
                diags.push(diag(
                    &format!("{path}.read"),
                    "seed once, read the sheet at execution, or keep the number on the sheet",
                ));
            } else if read == "linked"
                && row.get("sheet").is_some_and(|sheet| {
                    crate::migration::sheet_binding(sheet, "")
                        .is_ok_and(|binding| !crate::sheet::writable(&binding))
                })
            {
                diags.push(diag(&format!("{path}.read"), crate::sheet::NOT_WRITABLE));
            }
        }
        if (row.get("missing").is_some() || row.get("read").is_some()) && row.get("sheet").is_none()
        {
            diags.push(diag(&path, "missing and read need a sheet binding"));
        }
    }

    for (index, row) in rows(document, "facts").iter().enumerate() {
        let path = format!("facts.{index}");
        if let Some(name) = row.as_str() {
            ident(Some(&Value::String(name.to_string())), &path, &mut diags);
        } else if let Some(map) = row.as_object() {
            unknown(map, &path, &["id", "label", "type"], &mut diags);
            ident(row.get("id"), &format!("{path}.id"), &mut diags);
            if row.get("type").is_some_and(|value| value != "fact") {
                diags.push(diag(&format!("{path}.type"), "expected a fact"));
            }
        } else {
            diags.push(diag(&path, "a fact needs a name"));
        }
    }

    let mut tracks: BTreeMap<String, &Value> = BTreeMap::new();
    for (index, row) in rows(document, "tracks").iter().enumerate() {
        let path = format!("tracks.{index}");
        if row.get("id").is_some() {
            let tid = ident(row.get("id"), &format!("{path}.id"), &mut diags);
            if tracks.contains_key(&tid) {
                diags.push(diag(&path, "duplicate track"));
            }
            tracks.insert(tid, row);
            let lo = row.get("min").cloned().unwrap_or(Value::from(0));
            let start = row.get("initial").cloned().unwrap_or(Value::from(0));
            let hi = row.get("max");
            if !is_int(&lo)
                || !is_int(&start)
                || start.as_i64() < lo.as_i64()
                || hi.is_some_and(|value| !is_int(value) || start.as_i64() > value.as_i64())
            {
                diags.push(diag(&path, "check the starting value and track bounds"));
            }
            let owner = row.get("owner").map(|owner| owner.as_str().unwrap_or(""));
            if owner.is_some_and(|name| !matches!(name, "personal" | "shared")) {
                diags.push(diag(
                    &format!("{path}.owner"),
                    "a track is shared unless it belongs to each character",
                ));
            }
            if row.get("other_write").is_some_and(|flag| {
                !flag.is_boolean() || (flag == &Value::Bool(true) && owner != Some("personal"))
            }) {
                diags.push(diag(
                    &format!("{path}.other_write"),
                    "choose a personal track and a boolean permission",
                ));
            }
        } else {
            diags.push(diag(&path, "a track needs an id"));
        }
    }

    for (index, row) in rows(document, "zones").iter().enumerate() {
        let path = format!("zones.{index}");
        let Some(map) = row.as_object() else {
            diags.push(diag(&path, "a zone needs an id"));
            continue;
        };
        unknown(
            map,
            &path,
            &[
                "id",
                "initial",
                "owner",
                "visibility",
                "opposed_icons",
                "starts",
            ],
            &mut diags,
        );
        ident(row.get("id"), &format!("{path}.id"), &mut diags);
        if row
            .get("owner")
            .is_some_and(|owner| owner.as_str().map(str::trim).unwrap_or("").is_empty())
        {
            diags.push(diag(&format!("{path}.owner"), "unknown ownership"));
        }
        if let Some(visibility) = row.get("visibility") {
            if visibility
                .as_str()
                .is_none_or(|name| !VISIBILITY.contains(&name))
            {
                diags.push(diag(&format!("{path}.visibility"), "unknown visibility"));
            }
        }
        personal_pile(row, &path, &mut diags);
    }
    for (index, row) in rows(document, "cards").iter().enumerate() {
        let path = format!("cards.{index}");
        if row.as_str().is_some() {
            ident(Some(row), &path, &mut diags);
            continue;
        }
        let Some(map) = row.as_object() else {
            diags.push(diag(&path, "a card needs an id"));
            continue;
        };
        unknown(
            map,
            &path,
            &["id", "label", "icons", "cites", "gap", "text", "plays"],
            &mut diags,
        );
        ident(row.get("id"), &format!("{path}.id"), &mut diags);
    }

    let mut dice_ids = BTreeSet::new();
    for (index, row) in rows(document, "dice").iter().enumerate() {
        let path = format!("dice.{index}");
        let Some(map) = row.as_object() else {
            diags.push(diag(&path, "a die needs an id, a cap, and faces"));
            continue;
        };
        unknown(map, &path, &["id", "cap", "faces", "sheet"], &mut diags);
        let did = ident(row.get("id"), &format!("{path}.id"), &mut diags);
        if !dice_ids.insert(did) {
            diags.push(diag(&path, "duplicate die"));
        }
        let cap = row.get("cap");
        let mut cap_n = 0;
        if cap.is_none_or(|value| !is_int(value) || value.as_i64().unwrap_or(0) < 1) {
            diags.push(diag(&format!("{path}.cap"), "a die needs a positive cap"));
        } else {
            cap_n = cap.and_then(Value::as_i64).unwrap_or(0);
        }
        if row["sheet"].as_str().is_some_and(|list| !list.is_empty()) {
            continue;
        }
        let Some(faces) = row.get("faces").and_then(Value::as_array) else {
            diags.push(diag(
                &format!("{path}.faces"),
                "a die needs at least one face",
            ));
            continue;
        };
        if faces.is_empty() {
            diags.push(diag(
                &format!("{path}.faces"),
                "a die needs at least one face",
            ));
            continue;
        }
        for (face_index, face) in faces.iter().enumerate() {
            let face_path = format!("{path}.faces.{face_index}");
            let Some(map) = face.as_object() else {
                diags.push(diag(&face_path, "a face is blank or a map of attributes"));
                continue;
            };
            let mut total = 0;
            for (name, count) in map {
                if name.trim().is_empty() || name.chars().any(char::is_whitespace) {
                    diags.push(diag(&face_path, "a face attribute needs a short name"));
                }
                if !is_int(count) || count.as_i64().unwrap_or(0) < 1 {
                    diags.push(diag(
                        &format!("{face_path}.{name}"),
                        "a face shows a positive pip count",
                    ));
                } else {
                    total += count.as_i64().unwrap_or(0);
                }
            }
            if cap_n > 0 && total > cap_n {
                diags.push(diag(
                    &face_path,
                    &format!("a face may hold at most {cap_n} points"),
                ));
            }
        }
    }

    let Some(procedures) = document.get("procedures").and_then(Value::as_array) else {
        diags.push(diag("procedures", "a ruleset needs a procedure"));
        return diags;
    };
    let journeys = document.get("journeys").is_some_and(|node| !node.is_null());
    if journeys {
        diags.extend(
            crate::journeys::diagnose(document)
                .iter()
                .map(|row| diag(&row.path, &row.message)),
        );
    }
    if procedures.is_empty() {
        if journeys {
            return diags;
        }
        diags.push(diag("procedures", "a ruleset needs a procedure"));
        return diags;
    }

    let mut known: BTreeMap<String, &Value> = BTreeMap::new();
    for row in procedures {
        if let Some(id) = row.get("id").and_then(Value::as_str) {
            known.insert(id.to_string(), row);
        }
    }
    let boards = crate::boards::play::faults(document).into_iter();
    for (at, text) in boards.chain(crate::boards::play::step_faults(document)) {
        diags.push(diag(&at, &text));
    }
    for (at, text) in crate::setup::faults(document) {
        diags.push(diag(&at, &text));
    }
    for (at, text) in crate::teams::faults(document) {
        diags.push(diag(&at, text));
    }
    for (at, text) in crate::teams::step_faults(document) {
        diags.push(diag(&at, text));
    }
    let tricks = crate::card_play::faults(document).into_iter();
    let tricks = tricks.chain(crate::card_layouts::faults(document));
    let tricks = tricks.chain(crate::card_moves::faults(document));
    for (at, text) in tricks.chain(crate::turns::step_faults(document)) {
        diags.push(diag(&at, text));
    }
    derived_rules(document, &mut diags);
    if document.get("turns").is_some() {
        let whole = crate::journeys::expand(document).unwrap_or_else(|_| document.clone());
        let listed = rows(&whole, "procedures");
        let open = listed.iter().filter(|row| row["player_action"] == true);
        let actions = open.filter_map(|row| row["id"].as_str().map(str::to_string));
        for (at, text) in crate::turns::faults(document, &actions.collect()) {
            diags.push(diag(&at, text));
        }
        let numbers = always_there(document);
        for (index, phase) in rows(&document["turns"], "phases").iter().enumerate() {
            let by = &phase["order"]["by"];
            let at = format!("turns.phases.{index}.order.by");
            if by.is_object() && value_type(by, &numbers, &at, &mut diags) != "number" {
                diags.push(diag(&at, "players are put in order by a number"));
            }
        }
    }
    scoring(document, &mut diags);
    let events = crate::responses::events(document);
    let named: BTreeSet<&str> = (procedures.iter())
        .filter(|row| !row["responds"].is_null())
        .filter_map(|row| row["id"].as_str())
        .collect();
    let mut by_id = BTreeSet::new();
    let mut calls: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();
    for (index, proc) in procedures.iter().enumerate() {
        let mut path = format!("procedures.{index}");
        let Some(map) = proc.as_object() else {
            diags.push(diag(&path, "a procedure is a document"));
            continue;
        };
        unknown(map, &path, PROC_KEYS, &mut diags);
        if proc
            .get("player_action")
            .is_some_and(|value| !value.is_boolean())
        {
            diags.push(diag(
                &format!("{path}.player_action"),
                "choose player action or internal call",
            ));
        }
        if proc.get("target").is_some_and(|target| {
            target != "other_actor" || proc.get("player_action") != Some(&Value::Bool(true))
        }) {
            diags.push(diag(
                &format!("{path}.target"),
                "select another scene actor on a player action",
            ));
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
        if !pid.is_empty() && !by_id.insert(pid.clone()) {
            diags.push(diag(
                &format!("{path}.id"),
                "a procedure name is used twice",
            ));
        }
        if proc
            .get("label")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .is_none()
        {
            diags.push(diag(&format!("{path}.label"), "a procedure needs a label"));
        }
        if let Some(level) = proc.get("automation_level") {
            if !matches!(
                level.as_str(),
                Some("automated" | "assisted" | "adjudicated" | "manual")
            ) {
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
        if proc.get("available").is_some_and(contradicts) {
            diags.push(diag(
                &format!("{path}.available"),
                "these conditions contradict each other",
            ));
        }
        let mut env = always_there(document);
        for inp in proc
            .get("inputs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(_) = inp.as_object() else {
                diags.push(diag(
                    &format!("{path}.inputs"),
                    "an input needs a name and a type",
                ));
                continue;
            };
            let name = inp.get("name").and_then(Value::as_str).unwrap_or("");
            let mut kind = inp.get("type").and_then(Value::as_str).unwrap_or("");
            if !TYPES.contains(&kind) {
                diags.push(diag(
                    &format!("{path}.inputs.{}", if name.is_empty() { "?" } else { name }),
                    "unknown input type",
                ));
                kind = "number";
            }
            if let Some(scope) = inp.get("scope") {
                if scope.as_str().is_none_or(|value| !SCOPES.contains(&value)) {
                    diags.push(diag(
                        &format!("{path}.inputs.{name}.scope"),
                        "unknown scope",
                    ));
                }
            }
            if let Some(lifetime) = inp.get("lifetime") {
                if lifetime
                    .as_str()
                    .is_none_or(|value| !LIFETIMES.contains(&value))
                {
                    diags.push(diag(
                        &format!("{path}.inputs.{name}.lifetime"),
                        "unknown lifetime",
                    ));
                }
            }
            if let Some(visibility) = inp.get("visibility") {
                if visibility
                    .as_str()
                    .is_none_or(|value| !VISIBILITY.contains(&value))
                {
                    diags.push(diag(
                        &format!("{path}.inputs.{name}.visibility"),
                        "unknown visibility",
                    ));
                }
            }
            env.insert(format!("input.{name}"), kind.to_string());
            env.insert(name.to_string(), kind.to_string());
        }
        for read in proc
            .get("reads")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(name) = read.get("name").and_then(Value::as_str) {
                let kind = read
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("number")
                    .to_string();
                env.insert(format!("parent.{name}"), kind.clone());
                env.insert(name.to_string(), kind);
            }
        }
        for rid in resources.keys() {
            env.insert(format!("resource.{rid}"), "number".into());
            env.insert(format!("aim.resource.{rid}"), "number".into());
        }
        for row in rows(document, "values") {
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                let kind = match row.get("type").and_then(Value::as_str) {
                    Some("switch") => "boolean",
                    Some("list" | "table") => "collection",
                    Some("dice") => "entity",
                    _ => "number",
                };
                env.insert(format!("value.{id}"), kind.into());
            }
        }
        if !document["journeys"]["fight"].is_null() {
            env.insert(crate::journeys::FOES_NEAR.into(), "number".into());
        }
        let table = crate::teams::names(document).into_iter();
        for (name, _) in table.chain(crate::turns::refs(document)) {
            env.insert(name, "number".into());
        }
        for tid in tracks.keys() {
            env.insert(format!("track.{tid}"), "number".into());
        }
        for zone in rows(document, "zones") {
            if let Some(id) = zone.get("id").and_then(Value::as_str) {
                env.insert(format!("zone.{id}"), "collection".into());
                env.insert(format!("aim.zone.{id}"), "collection".into());
            }
        }
        for board in rows(document, "boards") {
            if let Some(id) = board["id"].as_str() {
                env.insert(format!("regions.{id}"), "collection".into());
            }
        }
        for card in rows(document, "cards") {
            if let Some(id) = card
                .as_str()
                .or_else(|| card.get("id").and_then(Value::as_str))
            {
                env.insert(format!("card.{id}"), "card".into());
            }
        }
        if proc.get("responds").is_some() {
            env.insert(crate::responses::ledger(""), "event".into());
            for (field, text) in crate::responses::procedure_faults(proc, &events, &named) {
                diags.push(diag(&format!("{path}.{field}"), &text));
            }
        }
        if proc.get("player_action").and_then(Value::as_bool) == Some(true) {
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
                for (kind, message) in [
                    (
                        "aim.zone.",
                        "an opposed pile is read when the action resolves",
                    ),
                    (
                        "aim.seat.",
                        "who the target is, is read when the action resolves",
                    ),
                    (
                        "aim.resource.",
                        "another seat's number is read when the action resolves",
                    ),
                ] {
                    if mentions_opposed(guard, kind) {
                        diags.push(diag(&format!("{path}.available"), message));
                    }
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
            let Some(resource) = cost.get("resource").and_then(Value::as_str) else {
                diags.push(diag(
                    &cpath,
                    "the cost names a resource that does not exist",
                ));
                continue;
            };
            let Some(row) = resources.get(resource) else {
                diags.push(diag(
                    &cpath,
                    "the cost names a resource that does not exist",
                ));
                continue;
            };
            let amount = cost.get("amount").cloned().unwrap_or(Value::from(1));
            if !is_int(&amount) || amount.as_i64().unwrap_or(0) < 1 {
                diags.push(diag(
                    &format!("{cpath}.amount"),
                    "a cost is a positive amount",
                ));
            } else {
                let maximum = row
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
        let mut assigned = BTreeSet::new();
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
            &tracks,
        );
        refuse_sum_without_difficulty(proc, &format!("{path}.steps"), &mut diags);
        calls.insert(pid, proc_calls);
        for (field, text) in crate::whole::faults(&proc["whole"]) {
            diags.push(diag(&format!("{path}.{field}"), &text));
        }
        for (at, node) in crate::whole::measures(&proc["whole"]).iter().enumerate() {
            let at = format!("{path}.whole.most.{at}");
            if value_type(node, &env, &at, &mut diags) != "number" {
                diags.push(diag(&at, "what the best way has most of is a number"));
            }
        }
        if crate::whole::wanted(&proc["whole"])
            && crate::disclosure::ahead_of_secrets(document, proc)
        {
            diags.push(diag(
                &format!("{path}.whole"),
                "looking ahead would tell a player about something only the GM sees",
            ));
        }
        for out in proc
            .get("outputs")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if out
                .get("type")
                .and_then(Value::as_str)
                .is_none_or(|kind| !TYPES.contains(&kind))
            {
                diags.push(diag(
                    &format!("{path}.outputs"),
                    "an output needs a name and a type",
                ));
                continue;
            }
            let name = out.get("name").and_then(Value::as_str).unwrap_or("");
            let kind = out.get("type").and_then(Value::as_str).unwrap_or("");
            if !assigned.contains(name) && !env.contains_key(name) {
                diags.push(diag(
                    &format!("{path}.outputs.{name}"),
                    "this output is never produced",
                ));
            } else if env.get(name).is_some_and(|have| have != kind)
                && !(kind == "number" && env.get(name).map(String::as_str) == Some("boolean"))
                && env.get(name).map(String::as_str) != Some(kind)
            {
                diags.push(diag(
                    &format!("{path}.outputs.{name}"),
                    &format!(
                        "this output is {}, and the procedure says {kind}",
                        env.get(name).map(String::as_str).unwrap_or("missing")
                    ),
                ));
            }
        }
    }
    cycles(&calls, &mut diags);
    diags
}

/// Roll settings that call one family's rules instead of the book's own.
const FAMILY_ROLL: &[&str] = &["family", "call", "with"];
const STORYTELLER_ROLL: &[&str] = &[
    "difficulty",
    "marginal_at",
    "complete_at",
    "exceptional_at",
    "extra",
];

/// What a step names outside itself: the condition it may put on another
/// character, the balance that lowers a strike, and the two rolls that belong
/// to one family. Only a book with no binding version may still use those.
/// Whether a sum gives away a number or a pile that players cannot see. How many
/// cards are in a pile is never a secret.
fn reads_private(node: &Value, private: &BTreeSet<String>) -> bool {
    match node {
        Value::Array(rows) => rows.iter().any(|row| reads_private(row, private)),
        Value::Object(map) => {
            let name = node["ref"].as_str().filter(|_| node["reading"] != "count");
            name.is_some_and(|name| private.contains(name))
                || map.values().any(|child| reads_private(child, private))
        }
        _ => false,
    }
}

/// The score lines and endings, and the numbers they count.
fn scoring(document: &Value, diags: &mut Vec<Diagnostic>) {
    for (at, text) in crate::scoring::faults(document) {
        diags.push(diag(&at, text));
    }
    let mut numbers: BTreeMap<String, String> = BTreeMap::new();
    let mut private = BTreeSet::new();
    for (list, name, kind) in [
        ("resources", "resource", "number"),
        ("tracks", "track", "number"),
        ("values", "value", "number"),
        ("zones", "zone", "collection"),
    ] {
        for row in rows(document, list) {
            let Some(id) = row["id"].as_str() else {
                continue;
            };
            let name = format!("{name}.{id}");
            // What one player keeps from the others, their score may show: the line
            // itself says who sees it. What only the GM sees stays off it.
            if row["visibility"] == "gm" {
                private.insert(name.clone());
            }
            numbers.insert(name, kind.into());
        }
    }
    for (at, count, open) in crate::scoring::counted(document) {
        if value_type(count, &numbers, &at, diags) != "number" {
            diags.push(diag(&at, "a score counts a number"));
        }
        if open && reads_private(count, &private) {
            let text =
                "players cannot see this number, so show the line at the end or keep it secret";
            diags.push(diag(&at, text));
        }
    }
}

fn named_targets(document: &Value, diags: &mut Vec<Diagnostic>) {
    for (index, row) in rows(document, "conditions").iter().enumerate() {
        if row
            .get("other_write")
            .is_some_and(|flag| !flag.is_boolean())
        {
            diags.push(diag(
                &format!("conditions.{index}.other_write"),
                "choose yes or no",
            ));
        }
    }
    let current = crate::input_sources::explicit(document);
    for proc in rows(document, "procedures") {
        let id = proc["id"].as_str().unwrap_or("?");
        let steps = proc["steps"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        step_targets(
            document,
            current,
            steps,
            &format!("procedures.{id}.steps"),
            diags,
        );
    }
}

fn step_targets(
    document: &Value,
    current: bool,
    steps: &[Value],
    path: &str,
    diags: &mut Vec<Diagnostic>,
) {
    for (index, step) in steps.iter().enumerate() {
        let at = format!("{path}.{index}");
        match step["op"].as_str() {
            Some("condition")
                if step["target"] == "other" || crate::selection::finds_seats(&step["target"]) =>
            {
                let id = step["id"].as_str().or(step["as"].as_str()).unwrap_or("");
                if !crate::offers::permits_other_condition(&document["conditions"], id) {
                    diags.push(diag(
                        &format!("{at}.target"),
                        "allow another seat to change this condition",
                    ));
                }
            }
            Some("strike") => {
                let named = step.get("penalty").filter(|id| !id.is_null());
                if named.is_some_and(|id| {
                    !rows(document, "resources")
                        .iter()
                        .any(|row| row["id"] == *id)
                }) {
                    diags.push(diag(
                        &format!("{at}.penalty"),
                        "missing reference. Choose a balance this book has",
                    ));
                }
            }
            Some("roll") if current => {
                if matches!(step["instrument"].as_str(), Some("family" | "storyteller")) {
                    diags.push(diag(
                        &format!("{at}.instrument"),
                        "only an older book can roll by one family's rules. Set this roll's dice, difficulty and results here",
                    ));
                }
                for key in FAMILY_ROLL.iter().chain(STORYTELLER_ROLL) {
                    if step.get(*key).is_some() {
                        diags.push(diag(
                            &format!("{at}.{key}"),
                            &format!("ignored argument {key}"),
                        ));
                    }
                }
            }
            _ => {}
        }
        for key in NESTED_STEPS {
            if let Some(nested) = step[key].as_array() {
                step_targets(document, current, nested, &format!("{at}.{key}"), diags);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_steps(
    steps: &[Value],
    env: &mut BTreeMap<String, String>,
    assigned: &mut BTreeSet<String>,
    calls: &mut Vec<(String, bool)>,
    path: &str,
    diags: &mut Vec<Diagnostic>,
    resources: &BTreeMap<String, &Value>,
    procedures: &BTreeMap<String, &Value>,
    tracks: &BTreeMap<String, &Value>,
) {
    for (index, step) in steps.iter().enumerate() {
        let at = format!("{path}.{index}");
        let Some(map) = step.as_object() else {
            diags.push(diag(&format!("{at}.op"), "unknown operation"));
            continue;
        };
        let op = step.get("op").and_then(Value::as_str).unwrap_or("");
        if !OPS.contains(&op) {
            diags.push(diag(&format!("{at}.op"), "unknown operation"));
            continue;
        }
        unknown(map, &at, &step_keys(op), diags);
        for key in ["steps", "then", "else"] {
            if step.get(key).is_some_and(|nested| !nested.is_array()) {
                diags.push(diag(&format!("{at}.{key}"), "steps are a list"));
            }
        }
        if step["target"]["picked"].is_string() {
            let kind = env.get(&crate::selection::ledger(&text_of(
                &step["target"]["picked"],
            )));
            if kind.map(String::as_str) != Some("seat") {
                diags.push(diag(
                    &format!("{at}.target"),
                    "choose characters an earlier step picked",
                ));
            }
        }
        if step["target"]["event"].is_string() {
            event_target(&step["target"], env, &format!("{at}.target"), diags);
        }
        // A change to each picked character can read what that one was given.
        env.remove(crate::selection::ITEM);
        if step["target"]["picked"].is_string() {
            env.insert(crate::selection::ITEM.into(), "seat".into());
        }
        match op {
            "gather" | "select" | "recheck" | "contest" => {
                selection_step(step, env, assigned, &at, diags)
            }
            "grade" => grade_step(step, env, assigned, &at, diags),
            "spin" => spin_step(step, env, assigned, &at, diags),
            "pay" | "pot" => payment_step(step, env, assigned, &at, diags),
            "respond" | "affect" => response_step(step, env, assigned, &at, diags),
            "roll" => {
                let count = step
                    .get("count")
                    .cloned()
                    .unwrap_or_else(|| serde_json::json!({"lit": 1}));
                value_type(&count, env, &format!("{at}.count"), diags);
                if let Some(mode) = step.get("mode") {
                    let family = step.get("instrument").and_then(Value::as_str) == Some("family");
                    if mode.as_str().is_none_or(|name| !MODES.contains(&name)) && !family {
                        diags.push(diag(&format!("{at}.mode"), "unknown die reading"));
                    }
                }
                if step.get("instrument").and_then(Value::as_str) == Some("family") {
                    if step
                        .get("family")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .is_none()
                        || step
                            .get("call")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|name| !name.is_empty())
                            .is_none()
                    {
                        diags.push(diag(&at, "a family roll names its ruleset and its call"));
                    }
                    let passed = step.get("with");
                    if passed.is_some_and(|value| !value.is_object()) {
                        diags.push(diag(
                            &format!("{at}.with"),
                            "a family roll passes named values",
                        ));
                    } else if let Some(map) = passed.and_then(Value::as_object) {
                        for (key, node) in map {
                            value_type(node, env, &format!("{at}.with.{key}"), diags);
                        }
                    }
                    for key in FAMILY_IGNORED {
                        if step.get(*key).is_some() {
                            diags.push(diag(
                                &format!("{at}.{key}"),
                                &format!("ignored argument {key}"),
                            ));
                        }
                    }
                    let named = passed.and_then(Value::as_object);
                    if step.get("against").is_some()
                        && named.is_none_or(|map| {
                            DIFFICULTY_KEYS.iter().all(|key| !map.contains_key(*key))
                        })
                    {
                        diags.push(diag(&format!("{at}.against"), "ignored argument against"));
                    }
                }
                let name = step.get("as").and_then(Value::as_str).unwrap_or("");
                if name.is_empty() {
                    diags.push(diag(&format!("{at}.as"), "a roll needs a name"));
                } else {
                    env.insert(name.to_string(), "roll".into());
                    assigned.insert(name.to_string());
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
                let inferred = if step.get("type").is_none() {
                    value_type(
                        step.get("value").unwrap_or(&Value::Null),
                        env,
                        &format!("{at}.value"),
                        diags,
                    )
                } else {
                    String::new()
                };
                let kind = step
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or(inferred.as_str());
                if step
                    .get("type")
                    .is_some_and(|value| value.as_str().is_none_or(|name| !TYPES.contains(&name)))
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
                let name = step
                    .get("name")
                    .and_then(Value::as_str)
                    .or_else(|| step.get("as").and_then(Value::as_str))
                    .unwrap_or("");
                if !name.is_empty() {
                    env.insert(
                        name.to_string(),
                        if TYPES.contains(&kind) {
                            kind.to_string()
                        } else {
                            "number".into()
                        },
                    );
                    assigned.insert(name.to_string());
                }
            }
            "read" => {
                value_type(
                    &serde_json::json!({
                        "read": step.get("roll"),
                        "reading": step.get("reading").cloned().unwrap_or(Value::from("sum")),
                        "at": step.get("at"),
                    }),
                    env,
                    &at,
                    diags,
                );
                if let Some(name) = step.get("as").and_then(Value::as_str) {
                    env.insert(name.to_string(), "number".into());
                    assigned.insert(name.to_string());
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
                if let Some(name) = step.get("as").and_then(Value::as_str) {
                    env.insert(name.to_string(), "number".into());
                    // Its margin and its two sides can be read back, as a roll's can.
                    env.insert(format!("compared.{name}"), "number".into());
                    assigned.insert(name.to_string());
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
                        if external
                            .get("domain")
                            .is_some_and(|domain| !declared_domain(domain))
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
                } else if let Some(most) = step.get("write") {
                    if !most
                        .as_i64()
                        .is_some_and(|most| (1..=WORDS).contains(&most))
                    {
                        diags.push(diag(
                            &format!("{at}.write"),
                            &format!("let a player write between 1 and {WORDS} characters"),
                        ));
                    }
                    let asks_one = step["options"].is_null() && step["participants"].is_null();
                    if step["type"] != "text" || !asks_one || !step["participant"].is_null() {
                        diags.push(diag(
                            &format!("{at}.write"),
                            "a written answer is the acting player's own words, with no others to pick",
                        ));
                    }
                } else if step["sealed"]["amount"].is_null()
                    && step
                        .get("options")
                        .and_then(Value::as_array)
                        .is_none_or(Vec::is_empty)
                {
                    diags.push(diag(&format!("{at}.options"), "a choice needs options"));
                }
                let kind = step
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("boolean");
                let options = step["options"].as_array();
                for (n, option) in options.into_iter().flatten().enumerate() {
                    let table = option.get("each");
                    let pile = table
                        .and_then(Value::as_str)
                        .filter(|id| id.starts_with("zone."));
                    if table.is_some_and(|table| table == "dice") {
                        if kind != "face" {
                            diags.push(diag(
                                &format!("{at}.type"),
                                "an answer for each face of a character's dice gives a face",
                            ));
                        }
                    } else if let Some(pile) = pile {
                        if !env.contains_key(pile) || kind != "card" {
                            diags.push(diag(
                                &format!("{at}.options.{n}.each"),
                                "an answer for each card in a pile names a pile and gives a card",
                            ));
                        }
                    } else if table.is_some_and(crate::card_play::each) {
                        // The book's tricks are checked as a whole.
                    } else if let Some(table) = table {
                        let known = table.as_str().and_then(|id| resources.get(id));
                        if known.is_none_or(|row| row["each"] != true) || kind != "number" {
                            diags.push(diag(
                                &format!("{at}.options.{n}.each"),
                                "choose numbers the sheet has one of for each name",
                            ));
                        }
                    }
                    let only = &option["only"];
                    if !only.is_null() && (option["each"].is_null() || !only.is_string()) {
                        diags.push(diag(
                            &format!("{at}.options.{n}.only"),
                            "name some of the numbers this answer offers",
                        ));
                    }
                    for (field, want) in [("value", kind), ("when", "boolean")] {
                        let path = format!("{at}.options.{n}.{field}");
                        if option[field].is_object()
                            && value_type(&option[field], env, &path, diags) != want
                        {
                            diags.push(diag(&path, &format!("this answer needs a {want}")));
                        }
                    }
                }
                if !TYPES.contains(&kind) {
                    diags.push(diag(&format!("{at}.type"), "unknown value type"));
                }
                if let Some(name) = step.get("as").and_then(Value::as_str) {
                    env.insert(name.to_string(), kind.to_string());
                    assigned.insert(name.to_string());
                }
                if let Some(name) = step.get("name_as").and_then(Value::as_str) {
                    env.insert(name.to_string(), "entity".into());
                    assigned.insert(name.to_string());
                }
                if step.get("ask").is_some() {
                    for (field, text) in crate::questions::faults(step) {
                        diags.push(diag(&format!("{at}.{field}"), text));
                    }
                    if let Some(rule) = step["ask"].get("when") {
                        value_type(rule, env, &format!("{at}.ask.when"), diags);
                    }
                    if let Some(name) = step["as"].as_str() {
                        if crate::seats::several(step["ask"]["who"].as_str().unwrap_or("")) {
                            env.insert(name.to_string(), crate::questions::ANSWERS.into());
                        }
                        env.insert(
                            crate::questions::ledger(name),
                            crate::questions::ANSWERS.into(),
                        );
                    }
                }
                if step.get("sealed").is_some() {
                    for (field, text) in crate::commitments::faults(step) {
                        diags.push(diag(&format!("{at}.{field}"), text));
                    }
                    if let Some(amount) = step["sealed"]["amount"].as_object() {
                        for key in ["from", "to"] {
                            let path = format!("{at}.sealed.amount.{key}");
                            let end = amount.get(key).unwrap_or(&Value::Null);
                            if end.is_null() || value_type(end, env, &path, diags) != "number" {
                                diags.push(diag(&path, "give a number"));
                            }
                        }
                    }
                }
                crate::commitments::declare(step, env);
                if step.get("participants").is_some_and(|seats| {
                    seats.as_array().is_none_or(|rows| {
                        rows.len() < 2
                            || rows
                                .iter()
                                .any(|seat| seat.as_str().is_none_or(|name| name.trim().is_empty()))
                    })
                }) {
                    diags.push(diag(
                        &format!("{at}.participants"),
                        "a simultaneous choice names at least two seats",
                    ));
                }
            }
            "call" => {
                let callee = step
                    .get("procedure")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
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
                        if spec.get("source").is_some() {
                            continue;
                        }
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
                        let Some(name) = out.get("name").and_then(Value::as_str) else {
                            continue;
                        };
                        let kind = out["type"].as_str().unwrap_or("number");
                        // Two calls to one procedure are told apart by the call's own name.
                        let own = step["as"].as_str().map(|call| format!("{call}.{name}"));
                        for name in own.into_iter().chain([name.to_string()]) {
                            env.insert(name.clone(), kind.to_string());
                            assigned.insert(name);
                        }
                    }
                    if let Some(name) = step.get("as").and_then(Value::as_str) {
                        env.insert(name.to_string(), "number".into());
                        assigned.insert(name.to_string());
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
                    if value_type(over, env, &format!("{at}.over"), diags) != "collection" {
                        diags.push(diag(&format!("{at}.over"), "repeat over a collection"));
                    }
                    if let Some(name) = step.get("as").and_then(Value::as_str) {
                        env.insert(name.to_string(), "entity".into());
                        assigned.insert(name.to_string());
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
                    tracks,
                );
            }
            "auction" => {
                let paid = |id: &str| {
                    let row = resources.get(id).copied().unwrap_or(&Value::Null);
                    let owner = row["owner"].as_str().unwrap_or("personal");
                    row.is_object() && owner == "personal" && row["each"] != true
                };
                let mut faults = crate::auctions::faults(step, paid);
                faults.extend(crate::questions::faults(step));
                for (field, text) in faults {
                    diags.push(diag(&format!("{at}.{field}"), text));
                }
                if let Some(rule) = step["ask"].get("when") {
                    value_type(rule, env, &format!("{at}.ask.when"), diags);
                }
                for (key, needed) in crate::auctions::numbers(step) {
                    let path = format!("{at}.{key}");
                    match &step[key] {
                        Value::Null if needed => diags.push(diag(&path, "give a number")),
                        Value::Null => {}
                        node if value_type(node, env, &path, diags) != "number" => {
                            diags.push(diag(&path, "give a number"));
                        }
                        _ => {}
                    }
                }
                let name = step["as"].as_str().unwrap_or("");
                for (name, kind) in [
                    (name.to_string(), "number"),
                    (format!("{name}.sold"), "boolean"),
                    (crate::commitments::rows_name(name), "number"),
                    (crate::questions::ledger(name), crate::questions::ANSWERS),
                ] {
                    env.insert(name.clone(), kind.into());
                    assigned.insert(name);
                }
            }
            "trade" => {
                let held = |id: &str| {
                    let row = resources.get(id).copied().unwrap_or(&Value::Null);
                    let owner = row["owner"].as_str().unwrap_or("personal");
                    row.is_object() && owner == "personal" && row["each"] != true
                };
                let mut faults = crate::agreements::faults(step, held);
                faults.extend(crate::questions::faults(step));
                for (field, text) in faults {
                    diags.push(diag(&format!("{at}.{field}"), text));
                }
                if let Some(rule) = step["ask"].get("when") {
                    value_type(rule, env, &format!("{at}.ask.when"), diags);
                }
                let path = format!("{at}.due");
                if !step["due"].is_null() && value_type(&step["due"], env, &path, diags) != "number"
                {
                    diags.push(diag(&path, "give a number"));
                }
                let name = step["as"].as_str().unwrap_or("");
                for (name, kind) in [
                    (name.to_string(), "boolean"),
                    (crate::commitments::rows_name(name), "boolean"),
                    (crate::questions::ledger(name), crate::questions::ANSWERS),
                ] {
                    env.insert(name.clone(), kind.into());
                    assigned.insert(name);
                }
            }
            "stake" | "share_out" => {
                let owned = |id: &str| {
                    let row = resources.get(id).copied().unwrap_or(&Value::Null);
                    let owner = row["owner"].as_str().unwrap_or("personal");
                    row.is_object() && owner == "personal" && row["each"] != true
                };
                let pot = format!("pot.{}", step["pot"].as_str().unwrap_or(""));
                let mut faults = crate::pots::faults(step, env.contains_key(&pot), owned);
                if op == "stake" {
                    faults.extend(crate::questions::faults(step));
                }
                for (field, text) in faults {
                    diags.push(diag(&format!("{at}.{field}"), text));
                }
                if let Some(rule) = step["ask"].get("when") {
                    value_type(rule, env, &format!("{at}.ask.when"), diags);
                }
                for key in crate::pots::NUMBERS {
                    let path = format!("{at}.{key}");
                    if !step[key].is_null() && value_type(&step[key], env, &path, diags) != "number"
                    {
                        diags.push(diag(&path, "give a number"));
                    }
                }
                if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
                    let more = match op == "stake" {
                        true => format!("{name}.{}", crate::pots::LEFT),
                        false => crate::commitments::rows_name(name),
                    };
                    for (name, kind) in [
                        (name.to_string(), "number"),
                        (more, "number"),
                        (crate::questions::ledger(name), crate::questions::ANSWERS),
                    ] {
                        env.insert(name.clone(), kind.into());
                        assigned.insert(name);
                    }
                }
            }
            "obey" => {
                for (field, text) in crate::duties::faults(step) {
                    diags.push(diag(&format!("{at}.{field}"), text));
                }
                let (_, faults) = crate::selection::faults(
                    &serde_json::json!({"op": "gather", "as": step["as"], "from": step["from"]}),
                    env,
                );
                for (field, text) in faults.into_iter().filter(|(field, _)| field != "as") {
                    diags.push(diag(&format!("{at}.{field}"), &text));
                }
                let kinds = crate::selection::sources(&step["from"]).into_iter();
                let kind = kinds
                    .filter_map(|source| crate::selection::kind_of(source, env))
                    .next()
                    .unwrap_or_else(|| "card".into());
                if !step["able"].is_null() {
                    let mut each = env.clone();
                    each.insert(crate::selection::ITEM.into(), kind);
                    let path = format!("{at}.able");
                    if value_type(&step["able"], &each, &path, diags) != "boolean" {
                        diags.push(diag(&path, "say when it can be done"));
                    }
                }
                let name = step["as"].as_str().unwrap_or("").to_string();
                env.insert(name.clone(), "entity".into());
                assigned.insert(name.clone());
                for (part, kind) in crate::duties::PARTS {
                    env.insert(format!("{name}.{part}"), kind.into());
                    assigned.insert(format!("{name}.{part}"));
                }
                for field in ["steps", "fails"] {
                    walk_steps(
                        step[field].as_array().map_or(&[], Vec::as_slice),
                        env,
                        assigned,
                        calls,
                        &format!("{at}.{field}"),
                        diags,
                        resources,
                        procedures,
                        tracks,
                    );
                }
            }
            "challenge" => {
                let mut faults = crate::claims::faults(step);
                faults.extend(crate::questions::faults(step));
                for (field, text) in faults {
                    diags.push(diag(&format!("{at}.{field}"), text));
                }
                if let Some(rule) = step["ask"].get("when") {
                    value_type(rule, env, &format!("{at}.ask.when"), diags);
                }
                let name = step["as"].as_str().unwrap_or("");
                for (name, kind) in [
                    (name.to_string(), "boolean"),
                    (crate::commitments::rows_name(name), "boolean"),
                    (crate::questions::ledger(name), crate::questions::ANSWERS),
                ] {
                    env.insert(name.clone(), kind.into());
                    assigned.insert(name);
                }
            }
            "prove" => {
                let question = step["asked"].as_str().unwrap_or("");
                let kept = procedures
                    .values()
                    .find_map(|row| crate::commitments::asked_by(&row["steps"], question))
                    .is_some_and(crate::commitments::keeps);
                let list = crate::selection::ledger(step["picked"].as_str().unwrap_or(""));
                let found = env.get(&list).is_some_and(|kind| kind == "card");
                for (field, text) in crate::claims::proof_faults(step, kept, found) {
                    diags.push(diag(&format!("{at}.{field}"), text));
                }
                if !step["is"].is_null() {
                    value_type(&step["is"], env, &format!("{at}.is"), diags);
                }
                let path = format!("{at}.needs");
                if !step["needs"].is_null()
                    && value_type(&step["needs"], env, &path, diags) != "number"
                {
                    diags.push(diag(&path, "give a number"));
                }
                if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
                    env.insert(name.to_string(), "boolean".into());
                    assigned.insert(name.to_string());
                }
            }
            "collect" => {
                let trade = step["asked"].as_str().unwrap_or("");
                let made = procedures
                    .values()
                    .find_map(|row| crate::agreements::made_by(&row["steps"], trade));
                if made.is_none_or(|made| made["later"].is_null()) {
                    diags.push(diag(
                        &format!("{at}.asked"),
                        "choose a trade where players can promise something for later",
                    ));
                }
                let name = step["as"].as_str().unwrap_or("");
                if name.is_empty() {
                    let path = format!("{at}.as");
                    diags.push(diag(&path, "name what is owed so later steps can read it"));
                }
                if !step["keep"].is_null() && !step["keep"].is_boolean() {
                    diags.push(diag(&format!("{at}.keep"), "this is on or off"));
                }
                env.insert(name.to_string(), "number".into());
                assigned.insert(name.to_string());
                if !step["when"].is_null() {
                    let path = format!("{at}.when");
                    if value_type(&step["when"], env, &path, diags) != "boolean" {
                        diags.push(diag(&path, "say when a promise holds"));
                    }
                }
                let ledger = crate::questions::ledger(name);
                env.insert(ledger.clone(), crate::questions::ANSWERS.into());
                assigned.insert(ledger);
                walk_steps(
                    step["steps"].as_array().map_or(&[], Vec::as_slice),
                    env,
                    assigned,
                    calls,
                    &format!("{at}.steps"),
                    diags,
                    resources,
                    procedures,
                    tracks,
                );
            }
            "tally" => {
                let question = step["asked"].as_str().unwrap_or("");
                let found = procedures
                    .values()
                    .find_map(|row| crate::commitments::asked_by(&row["steps"], question))
                    .filter(|found| found["op"] == "choice");
                let readable = found.is_some_and(crate::commitments::keeps)
                    || env.contains_key(&crate::commitments::rows_name(question));
                for (field, text) in crate::ballots::faults(step, found, readable) {
                    diags.push(diag(&format!("{at}.{field}"), text));
                }
                for key in ["weight", "at_least"] {
                    let path = format!("{at}.{key}");
                    if !step[key].is_null() && value_type(&step[key], env, &path, diags) != "number"
                    {
                        diags.push(diag(&path, "give a number"));
                    }
                }
                if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
                    let kind = found.map_or("text", crate::commitments::kind);
                    env.insert(name.to_string(), kind.into());
                    assigned.insert(name.to_string());
                    for (part, kind) in crate::ballots::PARTS {
                        env.insert(format!("{name}.{part}"), kind.into());
                        assigned.insert(format!("{name}.{part}"));
                    }
                }
            }
            "unseal" | "each_answer" => {
                let question = step["asked"].as_str().unwrap_or("");
                let found = procedures
                    .values()
                    .find_map(|row| crate::commitments::asked_by(&row["steps"], question));
                let kept = found.is_some_and(crate::commitments::keeps);
                let here = env.get(&crate::commitments::rows_name(question)).cloned();
                let kind = here.or_else(|| Some(crate::commitments::kind(found?).to_string()));
                let kind = kind.unwrap_or_else(|| "text".into());
                for (field, text) in crate::commitments::reader_faults(step, env, kept, &kind) {
                    diags.push(diag(&format!("{at}.{field}"), text));
                }
                let mut known = |name: String, kind: String| {
                    env.insert(name.clone(), kind);
                    assigned.insert(name);
                };
                if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
                    known(name.to_string(), kind.clone());
                    if op == "each_answer" {
                        known(format!("{name}.place"), "number".into());
                        known(format!("{name}.tied"), "number".into());
                    }
                }
                if op == "unseal" {
                    let answers = crate::questions::ANSWERS;
                    known(question.to_string(), answers.into());
                    known(crate::questions::ledger(question), answers.into());
                    known(crate::commitments::rows_name(question), kind);
                    continue;
                }
                if let Some(by) = step["order"].get("by") {
                    let path = format!("{at}.order.by");
                    if value_type(by, env, &path, diags) != "number" {
                        diags.push(diag(&path, "rank the players by a number"));
                    }
                }
                walk_steps(
                    step["steps"].as_array().map_or(&[], Vec::as_slice),
                    env,
                    assigned,
                    calls,
                    &format!("{at}.steps"),
                    diags,
                    resources,
                    procedures,
                    tracks,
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
                if when.is_some_and(|value| value.get("lit") == Some(&Value::Bool(false)))
                    && step.get("then").is_some()
                {
                    diags.push(diag(&format!("{at}.then"), "this branch can never run"));
                }
                if when.is_some_and(|value| value.get("lit") == Some(&Value::Bool(true)))
                    && step.get("else").is_some()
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
                    tracks,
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
                    tracks,
                );
            }
            "pool" => {
                for (symbol, id) in step["gives"].as_object().into_iter().flatten() {
                    if !id.as_str().is_some_and(|id| resources.contains_key(id)) {
                        diags.push(diag(
                            &format!("{at}.gives.{symbol}"),
                            "choose the number that takes what the dice show",
                        ));
                    }
                }
            }
            "face" => {
                if !step["picked"].is_null()
                    && value_type(&step["picked"], env, &format!("{at}.picked"), diags) != "face"
                {
                    diags.push(diag(&format!("{at}.picked"), "choose an earlier die face"));
                }
                let named = step["resource"].as_str().filter(|id| !id.is_empty());
                if let Some(id) = named.filter(|id| !resources.contains_key(*id)) {
                    diags.push(diag(
                        &format!("{at}.resource"),
                        &format!("missing reference {id}"),
                    ));
                }
            }
            "adjust" | "advance" => {
                if let Some(text) = (step["target"]["asked"].is_string())
                    .then(|| crate::questions::unread(&step["target"], env))
                    .flatten()
                {
                    diags.push(diag(&format!("{at}.target"), text));
                }
                if step["target"] == "other" || crate::selection::finds_seats(&step["target"]) {
                    let (kind, defined) = if op == "advance" {
                        ("track", tracks)
                    } else {
                        ("resource", resources)
                    };
                    let target = step
                        .get(kind)
                        .and_then(Value::as_str)
                        .and_then(|id| defined.get(id));
                    let personal = target
                        .and_then(|row| row.get("owner"))
                        .and_then(Value::as_str)
                        == Some("personal");
                    let writable = target
                        .and_then(|row| row.get("other_write"))
                        .and_then(Value::as_bool)
                        == Some(true);
                    let mixed = op == "adjust" && step.get("track").is_some();
                    if mixed || !personal || !writable {
                        diags.push(diag(
                            &format!("{at}.target"),
                            &format!("allow another seat to write this personal {kind}"),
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
                if let Some(by) = step.get("by") {
                    let table = step["resource"].as_str().and_then(|id| resources.get(id));
                    if table.is_none_or(|row| row["each"] != true) {
                        diags.push(diag(&format!("{at}.by"), ONE_OF_EACH));
                    }
                    value_type(by, env, &format!("{at}.by"), diags);
                }
                if let Some(amount) = step.get("amount") {
                    if !(op == "advance" && is_int(amount)) {
                        value_type(amount, env, &format!("{at}.amount"), diags);
                    }
                }
            }
            "board" => {
                if step["tile"].is_object() {
                    value_type(&step["tile"], env, &format!("{at}.tile"), diags);
                }
                for field in ["from", "to"] {
                    for (key, node) in crate::boards::pick::named_later(&step[field]) {
                        value_type(node, env, &format!("{at}.{field}.{key}"), diags);
                    }
                }
                for field in ["points", "spaces", "from", "to"] {
                    for (key, node) in crate::boards::pick::numbers(&step[field]) {
                        let path = format!("{at}.{field}.near.{key}");
                        if value_type(node, env, &path, diags) != "number" {
                            diags.push(diag(&path, "how far is a number"));
                        }
                    }
                    if matches!(field, "from" | "to") {
                        continue;
                    }
                    let Some(node) = step.get(field) else {
                        continue;
                    };
                    let path = format!("{at}.{field}");
                    if value_type(node, env, &path, diags) != "number" {
                        diags.push(diag(&path, "how far a piece goes is a number"));
                    }
                }
                if let Some(name) = step["as"].as_str() {
                    for (part, kind) in crate::boards::play::gives(step) {
                        env.insert(format!("{name}{part}"), (*kind).into());
                        assigned.insert(format!("{name}{part}"));
                    }
                    if step["do"] != "crossing" {
                        let whose = crate::questions::ledger(name);
                        env.insert(whose, crate::questions::ANSWERS.into());
                    }
                }
            }
            "condition" | "turn" | "seat" if step["target"]["asked"].is_string() => {
                if let Some(text) = crate::questions::unread(&step["target"], env) {
                    diags.push(diag(&format!("{at}.target"), text));
                }
            }
            "turn" if step["amount"].is_object() => {
                value_type(&step["amount"], env, &format!("{at}.amount"), diags);
            }
            "reroll" => {
                value_type(
                    &serde_json::json!({"read": step.get("roll"), "reading": "sum"}),
                    env,
                    &at,
                    diags,
                );
                if !step["picked"].is_null() {
                    let count = serde_json::json!({"picked": step["picked"], "do": "count"});
                    value_type(&count, env, &format!("{at}.picked"), diags);
                }
            }
            "target" => {
                if step
                    .get("who")
                    .and_then(Value::as_str)
                    .is_none_or(|who| !TARGETS.contains(&who))
                {
                    diags.push(diag(&format!("{at}.who"), "unknown target"));
                }
                if let Some(name) = step.get("as").and_then(Value::as_str) {
                    let kind = if step.get("who").and_then(Value::as_str) == Some("everyone") {
                        "collection"
                    } else {
                        "entity"
                    };
                    env.insert(name.to_string(), kind.into());
                    assigned.insert(name.to_string());
                }
            }
            "place" | "amend" | "move" => {
                if step["new"] == true && op == "place" {
                    if !step["card"].is_null() {
                        diags.push(diag(&format!("{at}.card"), "a new card has no other name"));
                    }
                    if let Some(name) = step.get("as").and_then(Value::as_str) {
                        env.insert(name.to_string(), "card".into());
                        assigned.insert(name.to_string());
                    }
                }
                let cites = step["cites"].as_array().into_iter().flatten();
                let cites = cites
                    .enumerate()
                    .map(|(n, cite)| (format!("cites.{n}"), cite, "card"));
                let own = [("card", "card"), ("label", "text"), ("text", "text")];
                let own = own.map(|(field, want)| (field.to_string(), &step[field], want));
                for (field, node, want) in own.into_iter().chain(cites) {
                    // An older book writes the card itself here, or a fixed value.
                    if !node["ref"].is_string() {
                        continue;
                    }
                    let path = format!("{at}.{field}");
                    if value_type(node, env, &path, diags) != want {
                        let kind = if want == "card" {
                            "card"
                        } else {
                            "written answer"
                        };
                        diags.push(diag(&path, &format!("choose an earlier {kind}")));
                    }
                }
            }
            "send" => {
                let cards = &step["cards"];
                let kind = |name: &Value| env.get(&crate::selection::ledger(&text_of(name)));
                if !cards["picked"].is_null() && kind(&cards["picked"]).is_none_or(|k| k != "card")
                {
                    diags.push(diag(
                        &format!("{at}.cards"),
                        "choose cards that an earlier step picked",
                    ));
                }
                if let Some(first) = cards.get("first") {
                    let path = format!("{at}.cards.first");
                    if value_type(first, env, &path, diags) != "number" {
                        diags.push(diag(&path, "this needs a number"));
                    }
                }
                let seat = &step["seat"];
                let unread = match (&seat["asked"], &seat["picked"]) {
                    (Value::String(_), _) => crate::questions::unread(seat, env).is_some(),
                    (_, Value::String(_)) => kind(&seat["picked"]).is_none_or(|k| k != "seat"),
                    _ => false,
                };
                if unread {
                    diags.push(diag(
                        &format!("{at}.seat"),
                        "choose players that an earlier step found",
                    ));
                }
                let beside = format!("{at}.beside");
                if !step["beside"].is_null()
                    && value_type(&step["beside"], env, &beside, diags) != "card"
                {
                    diags.push(diag(&beside, "choose an earlier card"));
                }
            }
            "climb" | "lay" => {
                let name = text_of(&step["cards"]["picked"]);
                let kind = env.get(&crate::selection::ledger(&name));
                if step["pass"] != true && kind.is_none_or(|kind| kind != "card") {
                    diags.push(diag(
                        &format!("{at}.cards"),
                        "choose cards that an earlier step picked",
                    ));
                }
                let onto = format!("{at}.onto");
                if !step["onto"].is_null() && value_type(&step["onto"], env, &onto, diags) != "card"
                {
                    diags.push(diag(&onto, "choose an earlier card"));
                }
                if let Some(name) = step["as"].as_str().filter(|_| op == "climb") {
                    let kind = crate::questions::ANSWERS;
                    env.insert(crate::questions::ledger(name), kind.into());
                }
            }
            "trick" => {
                if value_type(&step["card"], env, &format!("{at}.card"), diags) != "card" {
                    diags.push(diag(&format!("{at}.card"), "choose an earlier card"));
                }
                if let Some(name) = step["as"].as_str() {
                    let kind = crate::questions::ANSWERS;
                    env.insert(crate::questions::ledger(name), kind.into());
                }
            }
            "wait" => {
                if !matches!(
                    step.get("kind").and_then(Value::as_str),
                    Some("reaction" | "participant" | "choice" | "before" | "after")
                ) {
                    diags.push(diag(
                        &format!("{at}.kind"),
                        "a wait is a choice, a participant, a reaction, or a before or after window",
                    ));
                }
                if let Some(procedure) = step.get("procedure").and_then(Value::as_str) {
                    calls.push((procedure.to_string(), true));
                }
            }
            _ => {}
        }
    }
}

fn cycles(calls: &BTreeMap<String, Vec<(String, bool)>>, diags: &mut Vec<Diagnostic>) {
    let mut visiting = BTreeSet::new();
    let mut done = BTreeSet::new();
    fn walk(
        pid: &str,
        calls: &BTreeMap<String, Vec<(String, bool)>>,
        visiting: &mut BTreeSet<String>,
        done: &mut BTreeSet<String>,
        diags: &mut Vec<Diagnostic>,
    ) {
        if done.contains(pid) || !calls.contains_key(pid) {
            return;
        }
        if visiting.contains(pid) {
            return;
        }
        visiting.insert(pid.to_string());
        for (callee, bounded) in calls.get(pid).into_iter().flatten() {
            if callee.is_empty() {
                continue;
            }
            if !calls.contains_key(callee) {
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
                walk(callee, calls, visiting, done, diags);
            }
        }
        visiting.remove(pid);
        done.insert(pid.to_string());
    }
    for pid in calls.keys() {
        walk(pid, calls, &mut visiting, &mut done, diags);
    }
}

fn text_of(node: &Value) -> String {
    node.as_str().unwrap_or("").to_string()
}

/// A step that turns a number into one of the author's results.
fn grade_step(
    step: &Value,
    env: &mut BTreeMap<String, String>,
    assigned: &mut BTreeSet<String>,
    at: &str,
    diags: &mut Vec<Diagnostic>,
) {
    for (field, text) in crate::contests::faults(step) {
        diags.push(diag(&format!("{at}.{field}"), &text));
    }
    let mut holds = |node: &Value, field: &str, want: &str| {
        let path = format!("{at}.{field}");
        if !node.is_null() && value_type(node, env, &path, diags) != want {
            diags.push(diag(&path, &format!("this needs a {want}")));
        }
    };
    holds(&step["value"], "value", "number");
    for (index, band) in rows(step, "bands").into_iter().enumerate() {
        holds(&band["from"], &format!("bands.{index}.from"), "number");
        holds(&band["when"], &format!("bands.{index}.when"), "boolean");
    }
    match step["as"].as_str().filter(|name| !name.is_empty()) {
        Some(name) => {
            env.insert(name.into(), "text".into());
            crate::contests::known_bands(step, env);
            assigned.insert(name.into());
        }
        None => diags.push(diag(
            &format!("{at}.as"),
            "name the result so later steps can use it",
        )),
    }
}

fn spin_step(
    step: &Value,
    env: &mut BTreeMap<String, String>,
    assigned: &mut BTreeSet<String>,
    at: &str,
    diags: &mut Vec<Diagnostic>,
) {
    for (field, text) in crate::spinners::faults(step) {
        diags.push(diag(&format!("{at}.{field}"), &text));
    }
    for (index, part) in rows(step, "parts").into_iter().enumerate() {
        for field in ["width", "worth"] {
            let path = format!("{at}.parts.{index}.{field}");
            if !part[field].is_null() && value_type(&part[field], env, &path, diags) != "number" {
                diags.push(diag(&path, "this needs a number"));
            }
        }
    }
    let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) else {
        let text = "name the result so later steps can use it";
        return diags.push(diag(&format!("{at}.as"), text));
    };
    let kind = if crate::spinners::worth(step) {
        "number"
    } else {
        "text"
    };
    env.insert(name.into(), kind.into());
    let parts = serde_json::json!(crate::spinners::named(step)).to_string();
    env.insert(crate::contests::ledger(name), parts);
    assigned.insert(name.into());
}

/// A step that lets others answer an event, or that changes the one it answers.
fn response_step(
    step: &Value,
    env: &mut BTreeMap<String, String>,
    assigned: &mut BTreeSet<String>,
    at: &str,
    diags: &mut Vec<Diagnostic>,
) {
    for (field, text) in crate::responses::faults(step) {
        diags.push(diag(&format!("{at}.{field}"), &text));
    }
    if step["op"] == "affect" && !env.contains_key("event.") {
        diags.push(diag(
            at,
            "only a procedure that answers something can do this",
        ));
    }
    if !step["to"].is_null() {
        event_target(&step["to"], env, &format!("{at}.to"), diags);
    }
    let amount = &step["amount"];
    let path = format!("{at}.amount");
    if !amount.is_null() && value_type(amount, env, &path, diags) != "number" {
        diags.push(diag(&path, "this needs a number"));
    }
    if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
        if step["op"] == "respond" {
            env.insert(name.into(), "number".into());
            env.insert(crate::responses::ledger(name), "event".into());
            assigned.insert(name.into());
        }
    }
}

/// Whoever an event is about, or someone an earlier step picked.
fn event_target(
    target: &Value,
    env: &BTreeMap<String, String>,
    at: &str,
    diags: &mut Vec<Diagnostic>,
) {
    if let Some(name) = target["event"].as_str() {
        if !env.contains_key(&crate::responses::ledger(name)) {
            diags.push(diag(at, "choose something an earlier step announced"));
        }
    }
    if let Some(name) = target["picked"].as_str() {
        let kind = env.get(&crate::selection::ledger(name));
        if kind.map(String::as_str) != Some("seat") {
            diags.push(diag(at, "choose characters an earlier step picked"));
        }
    }
}

/// A step that pays, or that puts into a pot and settles it.
fn payment_step(
    step: &Value,
    env: &mut BTreeMap<String, String>,
    assigned: &mut BTreeSet<String>,
    at: &str,
    diags: &mut Vec<Diagnostic>,
) {
    let pots = env.keys().filter_map(|name| name.strip_prefix("pot."));
    for (field, text) in crate::payments::faults(step, &pots.collect()) {
        diags.push(diag(&format!("{at}.{field}"), &text));
    }
    let costs = |rows: &Value, field: String, diags: &mut Vec<Diagnostic>| {
        for (index, cost) in rows.as_array().into_iter().flatten().enumerate() {
            let path = format!("{at}.{field}.{index}");
            let name = text_of(&cost["resource"]);
            if !name.is_empty() && !env.contains_key(&format!("resource.{name}")) {
                diags.push(diag(&format!("{path}.resource"), "choose what this costs"));
            }
            let amount = &cost["amount"];
            if !amount.is_null() && value_type(amount, env, &path, diags) != "number" {
                diags.push(diag(&path, "this needs a number"));
            }
        }
    };
    costs(&step["costs"], "costs".into(), diags);
    for (index, way) in rows(step, "ways").into_iter().enumerate() {
        costs(&way["costs"], format!("ways.{index}.costs"), diags);
        let path = format!("{at}.ways.{index}.when");
        let when = &way["when"];
        if !when.is_null() && value_type(when, env, &path, diags) != "boolean" {
            diags.push(diag(&path, "this needs a boolean"));
        }
    }
    if step["op"] == "pot" {
        let name = text_of(&step["resource"]);
        if !name.is_empty() && !env.contains_key(&format!("resource.{name}")) {
            diags.push(diag(
                &format!("{at}.resource"),
                "choose what goes into the pot",
            ));
        }
        let amount = &step["amount"];
        let path = format!("{at}.amount");
        if !amount.is_null() && value_type(amount, env, &path, diags) != "number" {
            diags.push(diag(&path, "this needs a number"));
        }
    }
    if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
        if step["op"] == "pay" {
            env.insert(name.into(), "text".into());
            crate::payments::known_ways(step, env);
            assigned.insert(name.into());
        }
    }
}

/// A step that picks from a collection, and the name it leaves behind.
fn selection_step(
    step: &Value,
    env: &mut BTreeMap<String, String>,
    assigned: &mut BTreeSet<String>,
    at: &str,
    diags: &mut Vec<Diagnostic>,
) {
    use crate::selection;
    let (kind, faults) = selection::faults(step, env);
    for (field, text) in faults {
        diags.push(diag(&format!("{at}.{field}"), &text));
    }
    let Some(kind) = kind else {
        return;
    };
    let mut each = env.clone();
    each.insert(selection::ITEM.into(), kind.clone());
    if step["op"] == "contest" {
        if kind != "seat" {
            diags.push(diag(&format!("{at}.from"), "only characters throw dice"));
        }
        for (field, text) in crate::contests::faults(step) {
            diags.push(diag(&format!("{at}.{field}"), &text));
        }
    }
    for (field, want) in [
        ("where", "boolean"),
        ("by", "number"),
        ("same", ""),
        ("count", "number"),
        ("sides", "number"),
        ("success_at", "number"),
        ("bonus", "number"),
        ("against", "number"),
    ] {
        if let Some(node) = step.get(field) {
            let path = format!("{at}.{field}");
            if value_type(node, &each, &path, diags) != want && !want.is_empty() {
                diags.push(diag(&path, &format!("this needs a {want}")));
            }
        }
    }
    for field in [
        "take",
        "size",
        "least",
        "most",
        "total",
        "each_least",
        "each_most",
    ] {
        if let Some(node) = step.get(field) {
            let path = format!("{at}.{field}");
            if value_type(node, env, &path, diags) != "number" {
                diags.push(diag(&path, "this needs a number"));
            }
        }
    }
    if let Some(rule) = step["ask"].get("when") {
        value_type(rule, env, &format!("{at}.ask.when"), diags);
    }
    if let Some(name) = step.get("as").and_then(Value::as_str) {
        env.insert(name.to_string(), "collection".into());
        env.insert(selection::ledger(name), kind);
        assigned.insert(name.to_string());
    }
}

/// What any rule can read, whichever action it belongs to.
fn always_there(document: &Value) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    let mut add = |list: &str, name: &str, kind: &dyn Fn(&Value) -> &'static str| {
        for row in rows(document, list) {
            if let Some(id) = row["id"].as_str().or(row.as_str()) {
                env.insert(format!("{name}.{id}"), kind(row).to_string());
            }
        }
    };
    add("resources", "resource", &|_| "number");
    add("tracks", "track", &|_| "number");
    add("values", "value", &|row| match row["type"].as_str() {
        Some("switch") => "boolean",
        Some("list" | "table") => "collection",
        Some("dice") => "entity",
        _ => "number",
    });
    add("conditions", "condition", &|_| "boolean");
    add("pots", "pot", &|_| "pot");
    for name in ["derived", "aim.derived"] {
        add("derived", name, &|row| {
            if row["type"] == "boolean" {
                "boolean"
            } else {
                "number"
            }
        });
    }
    env
}

/// What is wrong with the values a book works out, and with what changes them.
/// Every rule that counts what was done, wherever it stands.
fn counts(
    node: &Value,
    at: &str,
    known: &BTreeSet<&str>,
    document: &Value,
    diags: &mut Vec<Diagnostic>,
) {
    let under = |key: &str| match at {
        "" => key.to_string(),
        at => format!("{at}.{key}"),
    };
    match node {
        Value::Array(rows) => {
            for (slot, row) in rows.iter().enumerate() {
                counts(row, &under(&slot.to_string()), known, document, diags);
            }
        }
        Value::Object(map) => {
            if map.contains_key("done") {
                let turns = crate::turns::used(document);
                for (field, text) in crate::history::faults(node, known, turns) {
                    diags.push(diag(&under(&field), &text));
                }
            }
            for (key, child) in map {
                counts(child, &under(key), known, document, diags);
            }
        }
        _ => {}
    }
}

fn derived_rules(document: &Value, diags: &mut Vec<Diagnostic>) {
    for (at, text) in crate::modifiers::faults(document) {
        diags.push(diag(&at, &text));
    }
    let known: BTreeSet<&str> = rows(document, "procedures")
        .iter()
        .filter_map(|row| row["id"].as_str())
        .collect();
    counts(document, "", &known, document, diags);
    let mut seen = BTreeSet::new();
    for (at, row) in rows(document, "pots").iter().enumerate() {
        let id = row["id"].as_str().unwrap_or("");
        if id.is_empty() || !seen.insert(id) {
            diags.push(diag(
                &format!("pots.{at}.id"),
                "give this pot a name of its own",
            ));
        }
    }
    let mut env = always_there(document);
    env.retain(|name, _| !name.starts_with("aim."));
    if !document["journeys"]["fight"].is_null() {
        env.insert(crate::journeys::FOES_NEAR.into(), "number".into());
    }
    let mut holds = |node: &Value, at: String, want: &str| {
        if !node.is_null() && value_type(node, &env, &at, diags) != want {
            let text = match want {
                "number" => "this must be a number",
                _ => "this must be a rule that is true or false",
            };
            diags.push(diag(&at, text));
        }
    };
    for (at, row) in rows(document, "derived").iter().enumerate() {
        let want = match row["type"] == "boolean" {
            true => "boolean",
            false => "number",
        };
        holds(&row["base"], format!("derived.{at}.base"), want);
    }
    for (at, row) in rows(document, "modifiers").iter().enumerate() {
        holds(&row["by"], format!("modifiers.{at}.by"), "number");
        holds(&row["when"], format!("modifiers.{at}.when"), "boolean");
    }
    for (at, row) in rows(document, "derived").iter().enumerate() {
        let id = row["id"].as_str().unwrap_or("");
        if row["shown"] == true && crate::disclosure::derived_for_the_gm(document, id) {
            diags.push(diag(
                &format!("derived.{at}.shown"),
                "this would show players a number that only the GM sees",
            ));
        }
    }
}

fn value_type(
    node: &Value,
    env: &BTreeMap<String, String>,
    path: &str,
    diags: &mut Vec<Diagnostic>,
) -> String {
    let Some(map) = node.as_object() else {
        diags.push(diag(
            path,
            "a value is a literal, a reference, a reading, or arithmetic",
        ));
        return "number".into();
    };
    if let Some(lit) = map.get("lit") {
        if let Some(declared) = map.get("type") {
            if declared.as_str().is_none_or(|kind| !TYPES.contains(&kind)) {
                diags.push(diag(&format!("{path}.type"), "unknown value type"));
            }
            if let Some(kind) = declared.as_str() {
                return kind.to_string();
            }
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
    if let Some(name) = map.get("ref").and_then(Value::as_str) {
        let Some(kind) = env.get(name) else {
            diags.push(diag(path, &format!("missing reference {name}")));
            return "number".into();
        };
        if let Some(by) = map.get("by") {
            if !name.contains("resource.") {
                diags.push(diag(&format!("{path}.by"), ONE_OF_EACH));
            }
            value_type(by, env, &format!("{path}.by"), diags);
        }
        if let Some(reading) = map.get("reading") {
            if reading.as_str() == Some("matching") {
                if !name.starts_with("resource.") {
                    diags.push(diag(path, "a matching reading needs a resource"));
                }
                if map.get("at").is_none() {
                    diags.push(diag(
                        &format!("{path}.at"),
                        "a matching reading needs the digest",
                    ));
                }
            } else {
                if reading
                    .as_str()
                    .is_none_or(|value| !PILE_READINGS.contains(&value))
                {
                    diags.push(diag(&format!("{path}.reading"), "unknown reading"));
                }
                if name.starts_with("aim.zone.") {
                    if reading.as_str() != Some("icons") {
                        diags.push(diag(path, "an opposed pile reading is icons"));
                    }
                    if map
                        .get("at")
                        .and_then(|at| at.get("lit"))
                        .and_then(Value::as_str)
                        .is_none_or(str::is_empty)
                    {
                        diags.push(diag(&format!("{path}.at"), "name the opposed icon"));
                    }
                } else if !(name.starts_with("zone.") || name.starts_with("card.")) {
                    diags.push(diag(path, "a pile reading needs a zone or a card"));
                }
                if reading.as_str() == Some("icons") && map.get("at").is_none() {
                    diags.push(diag(
                        &format!("{path}.at"),
                        "an icon reading needs the icon name",
                    ));
                }
            }
            return "number".into();
        }
        return kind.clone();
    }
    if let Some(what) = map.get("pieces") {
        for (key, node) in crate::boards::pick::numbers(&what["where"]) {
            let path = format!("{path}.pieces.where.near.{key}");
            if value_type(node, env, &path, diags) != "number" {
                diags.push(diag(&path, "how far is a number"));
            }
        }
        for (key, node) in crate::boards::pick::named_later(&what["where"]) {
            value_type(node, env, &format!("{path}.pieces.where.{key}"), diags);
        }
        let looks_at = env.get(crate::selection::ITEM).map(String::as_str);
        if what["whose"] == crate::boards::pick::EACH && looks_at != Some("seat") {
            let text = "only a rule that looks at each player can count each one's pieces";
            diags.push(diag(&format!("{path}.pieces.whose"), text));
        }
        return "number".into();
    }
    if map.contains_key("asked") {
        if let Some(text) = crate::questions::unread(node, env) {
            diags.push(diag(path, text));
        }
        return "number".into();
    }
    if let Some(field) = map.get("item") {
        let kind = env.get(crate::selection::ITEM);
        let field = field.as_str().unwrap_or("");
        let found = kind.and_then(|kind| crate::selection::field_type(kind, field));
        let named = ["resource.", "track.", "derived.", "condition."]
            .iter()
            .any(|start| field.starts_with(start));
        if found.is_none() || (named && !env.contains_key(field)) {
            diags.push(diag(path, "choose something each of these has"));
        }
        let held = env.get(field).filter(|_| named && found.is_some());
        return held.map_or(found.unwrap_or("number"), |kind| kind).into();
    }
    if let Some(name) = map.get("event") {
        if !env.contains_key(&crate::responses::ledger(&text_of(name))) {
            diags.push(diag(path, "choose something an earlier step announced"));
        }
        let what = map.get("what").map_or("amount".into(), text_of);
        let found = crate::responses::READS.iter().find(|(id, _)| *id == what);
        if found.is_none() {
            diags.push(diag(path, "choose what to read about it"));
        }
        let number = found.is_none_or(|(_, number)| *number);
        return if number { "number" } else { "boolean" }.into();
    }
    if map.contains_key("done") {
        return "number".into();
    }
    if let Some(name) = map.get("pot") {
        if !env.contains_key(&format!("pot.{}", text_of(name))) {
            diags.push(diag(path, "choose a pot this book has"));
        }
        let of = text_of(&map.get("resource").cloned().unwrap_or_default());
        if !of.is_empty() && !env.contains_key(&format!("resource.{of}")) {
            diags.push(diag(path, "choose something the pot can hold"));
        }
        let locked = map.get("locked").is_some_and(|on| *on == true);
        return if locked { "boolean" } else { "number" }.into();
    }
    if let Some(name) = map.get("graded") {
        let bands = env.get(&crate::contests::ledger(&text_of(name)));
        let bands: Vec<String> = bands
            .and_then(|bands| serde_json::from_str(bands).ok())
            .unwrap_or_default();
        let asked = match &map.get("is") {
            Some(Value::Array(rows)) => rows.iter().map(text_of).collect(),
            Some(one) => vec![text_of(one)],
            None => vec![],
        };
        if asked.is_empty() || asked.iter().any(|band| !bands.contains(band)) {
            diags.push(diag(path, "choose a result an earlier step can give"));
        }
        return "boolean".into();
    }
    if let Some(name) = map.get("picked") {
        let Some(kind) = env.get(&crate::selection::ledger(&text_of(name))) else {
            diags.push(diag(path, "choose something an earlier step picked"));
            return "number".into();
        };
        if let Some(of) = map.get("of") {
            let mut inner = env.clone();
            inner.insert(crate::selection::ITEM.into(), kind.clone());
            value_type(of, &inner, &format!("{path}.of"), diags);
        }
        let does = map
            .get("do")
            .map_or("count", |does| does.as_str().unwrap_or(""));
        if !crate::selection::DOES.contains(&does) {
            diags.push(diag(&format!("{path}.do"), "unknown sum"));
        }
        return "number".into();
    }
    if map.contains_key("read") {
        let roll = map.get("read").and_then(Value::as_str).unwrap_or("");
        let have = env.get(roll).map(String::as_str);
        if have != Some("roll") && !have.is_some_and(|kind| kind.starts_with("roll")) {
            if !env.contains_key(roll) {
                diags.push(diag(path, &format!("missing reference {roll}")));
            } else if !matches!(have, Some("roll" | "card" | "token"))
                && !env.contains_key(&format!("compared.{roll}"))
            {
                diags.push(diag(path, &format!("{roll} is not a captured result")));
            }
        }
        let reading = map
            .get("reading")
            .map_or("sum", |name| name.as_str().unwrap_or(""));
        if !READINGS.contains(&reading) {
            diags.push(diag(&format!("{path}.reading"), "unknown reading"));
        }
        if reading == "symbols" && crate::executor::symbol_name(map.get("at")).is_empty() {
            diags.push(diag(
                &format!("{path}.at"),
                "name the symbol to count, or blank",
            ));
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
        let parts = map.get(key).and_then(Value::as_array);
        if parts.is_none_or(Vec::is_empty) {
            diags.push(diag(
                &format!("{path}.{key}"),
                "a requirement needs a condition",
            ));
        } else if let Some(parts) = parts {
            for (index, part) in parts.iter().enumerate() {
                if value_type(part, env, &format!("{path}.{key}.{index}"), diags) != "boolean" {
                    diags.push(diag(
                        &format!("{path}.{key}.{index}"),
                        "a requirement must be boolean",
                    ));
                }
            }
        }
        return "boolean".into();
    }
    if map.contains_key("calc") {
        let op = map.get("calc").and_then(Value::as_str).unwrap_or("");
        if !CALCS.contains(&op) {
            diags.push(diag(&format!("{path}.calc"), "unknown arithmetic"));
        }
        let args = map.get("of").and_then(Value::as_array);
        if args.is_none_or(Vec::is_empty) {
            diags.push(diag(&format!("{path}.of"), "arithmetic needs a value"));
        } else if let Some(args) = args {
            for (index, arg) in args.iter().enumerate() {
                let kind = value_type(arg, env, &format!("{path}.of.{index}"), diags);
                if matches!(op, "eq" | "gt" | "lt" | "gte" | "lte") {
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
        if let Some(rounding) = map.get("round") {
            if rounding
                .as_str()
                .is_none_or(|value| !ROUNDS.contains(&value))
            {
                diags.push(diag(
                    &format!("{path}.round"),
                    "rounding is floor, ceil, nearest, even, or zero",
                ));
            }
        }
        return if matches!(op, "eq" | "gt" | "lt" | "gte" | "lte") {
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
    let yes: BTreeSet<_> = found
        .iter()
        .filter(|(_, sign)| *sign)
        .map(|(name, _)| name.clone())
        .collect();
    let no: BTreeSet<_> = found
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
    } else if let Some(name) = map.get("fact").and_then(Value::as_str) {
        found.push((name.to_string(), sign));
    }
}

fn declared_domain(domain: &Value) -> bool {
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
        .any(|key| !matches!(key.as_str(), "type" | "min" | "max"))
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
    external.get("domain").is_some_and(declared_domain)
}

fn sheet_binding(sheet: Option<&Value>, path: &str, diags: &mut Vec<Diagnostic>) {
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
        if value
            .as_str()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .is_none()
        {
            diags.push(diag(path, "sheet needs a named field"));
        }
        return;
    }
    if SHEET_FLAGS.contains(&kind.as_str()) {
        if value != &Value::Bool(true) {
            diags.push(diag(path, "sheet flag must be true"));
        }
        return;
    }
    diags.push(diag(path, "unknown sheet binding"));
}

/// Every field one operation reads. Studio checks that it can edit each one.
pub fn step_keys(op: &str) -> Vec<&'static str> {
    let extra: &[&str] = match op {
        "roll" => &[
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
        "read" => &["roll", "reading", "at"],
        "compare" => &["left", "right", "lower_wins"],
        "set" => &["name", "value", "type"],
        "adjust" => &["resource", "by", "track", "amount", "set", "target"],
        "condition" => &["id", "target", "duration", "remove"],
        "choice" => &[
            "options",
            "type",
            "participant",
            "participants",
            "prompt",
            "external",
            "name_as",
            "write",
            "ask",
            "sealed",
        ],
        "unseal" => &["asked", "whose", "next"],
        "each_answer" => &["asked", "order", "low_first", "rounds", "steps"],
        "auction" => &[
            "prompt", "ask", "style", "resource", "most", "from", "raise", "reserve", "price",
            "tie", "rounds", "back", "change",
        ],
        "trade" => &[
            "prompt", "ask", "goods", "rounds", "private", "later", "due",
        ],
        "challenge" => &["prompt", "ask", "order", "yes", "no"],
        "prove" => &["asked", "is", "picked", "needs", "shows"],
        "stake" => &["ask", "resource", "pot", "first", "raise", "most", "grows"],
        "share_out" => &["pot", "resource", "by", "low", "keep"],
        "obey" => &["prompt", "from", "order", "able", "steps", "fails"],
        "collect" => &["asked", "when", "keep", "steps"],
        "tally" => &["asked", "weight", "at_least", "abstain", "needs", "tie"],
        "wait" => &["kind", "procedure", "optional", "prompt"],
        "call" => &["procedure", "inputs", "max_depth"],
        "repeat" => &["max", "steps", "stop_when", "over"],
        "branch" => &["when", "then", "else"],
        "commit" => &[],
        "cancel" => &["refund", "stop"],
        "draw" => &["from", "to", "count", "reshuffle_from"],
        "shuffle" => &["zone", "into"],
        "move" => &["card", "from", "to"],
        "place" => &[
            "card",
            "new",
            "zone",
            "label",
            "text",
            "cites",
            "keep_cites",
            "gap",
            "icons",
        ],
        "amend" => &[
            "card",
            "label",
            "text",
            "cites",
            "keep_cites",
            "gap",
            "icons",
        ],
        "face" => &[
            "die",
            "index",
            "attribute",
            "resource",
            "picked",
            "clear",
            "new",
            "sides",
        ],
        "pool" => &["gives"],
        "react" => &["die", "blow", "attribute", "cost", "defence"],
        "strike" => &[
            "attribute",
            "damage",
            "ac",
            "sides",
            "cost",
            "auto_hit",
            "auto_miss",
            "penalty",
        ],
        "reveal" => &["card", "zone"],
        "search" => &["zone", "card"],
        "exchange" => &["left", "right"],
        "exhaust" | "ready" => &["card"],
        "token_draw" => &["from", "reveal", "keep_in", "empty", "refill"],
        "token_transfer" => &["token", "to"],
        "token_face" => &["token", "face"],
        "token_return" => &["token", "to"],
        "effect" => &[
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
            "replace",
        ],
        "emit" => &["event", "for", "payload"],
        "end" => &["outcome"],
        "advance" => &["track", "amount", "target"],
        "unlock" => &["ability", "target"],
        "target" => &["who", "of"],
        "board" => &crate::boards::play::STEP_KEYS,
        "turn" => &["do", "target", "kind", "amount", "phase"],
        "seat" => &["do", "target", "team", "role"],
        "trick" => &["trick", "card"],
        "send" => &crate::card_moves::KEYS,
        "climb" => &["of", "cards", "pass"],
        "lay" => &["of", "cards", "onto"],
        "gather" => &[
            "from", "without", "where", "same", "size", "by", "order", "take", "ties",
        ],
        "select" => &[
            "from",
            "without",
            "where",
            "how",
            "least",
            "most",
            "total",
            "each_least",
            "each_most",
            "spare",
            "slots",
            "ordered",
            "prompt",
            "none",
            "ask",
        ],
        "recheck" => &["of", "gone"],
        "contest" => &[
            "from",
            "without",
            "where",
            "count",
            "sides",
            "mode",
            "success_at",
            "bonus",
            "lower_wins",
            "keep",
            "against",
            "ties",
        ],
        "grade" => &["value", "bands"],
        "spin" => &["parts"],
        "respond" => &[
            "event",
            "amount",
            "target",
            "who",
            "target_first",
            "hide",
            "prompt",
        ],
        "affect" => &["do", "amount", "to"],
        "pay" => &["ways", "may", "none", "prompt", "ask"],
        "pot" => &[
            "do", "pot", "resource", "amount", "target", "costs", "extra",
        ],
        "reroll" => &["roll", "count", "indices", "picked", "success_at", "sides"],
        _ => &[],
    };
    STEP_COMMON.iter().chain(extra.iter()).copied().collect()
}

fn rows<'a>(document: &'a Value, key: &str) -> Vec<&'a Value> {
    document
        .get(key)
        .and_then(Value::as_array)
        .map(|rows| rows.iter().collect())
        .unwrap_or_default()
}

fn unknown(
    row: &serde_json::Map<String, Value>,
    path: &str,
    allowed: &[&str],
    diags: &mut Vec<Diagnostic>,
) {
    for key in row.keys() {
        if !allowed.contains(&key.as_str()) {
            diags.push(diag(
                &format!("{path}.{key}"),
                &format!("unknown field {key}"),
            ));
        }
    }
}

fn ident(value: Option<&Value>, path: &str, diags: &mut Vec<Diagnostic>) -> String {
    let text = value
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if text.is_empty() || text.len() > 64 || text.chars().any(char::is_whitespace) {
        diags.push(diag(path, "needs a short name with no spaces"));
    }
    text
}

/// Opposed icons and starting hands need a pile that each character owns.
fn personal_pile(row: &Value, path: &str, diags: &mut Vec<Diagnostic>) {
    let personal = row.get("owner").and_then(Value::as_str) == Some("personal");
    if let Some(icons) = row.get("opposed_icons") {
        let at = format!("{path}.opposed_icons");
        let hidden = row
            .get("visibility")
            .is_none_or(|sight| sight.is_null() || sight == "owner");
        match icons.as_array().filter(|icons| !icons.is_empty()) {
            Some(icons) if personal && hidden => {
                distinct(icons.iter().map(Some), &at, "duplicate icon", diags);
            }
            _ => diags.push(diag(&at, "choose icons on an owner-visible personal pile")),
        }
    }
    if let Some(starts) = row.get("starts") {
        let at = format!("{path}.starts");
        let Some(starts) = starts.as_object().filter(|_| personal) else {
            diags.push(diag(
                &at,
                "choose starting cards for each actor on a personal pile",
            ));
            return;
        };
        for (actor, cards) in starts {
            ident(Some(&Value::String(actor.clone())), &at, diags);
            let Some(cards) = cards.as_array() else {
                diags.push(diag(&at, "starting cards are a list"));
                continue;
            };
            let names = cards.iter().map(|card| {
                if card.is_object() {
                    card.get("id")
                } else {
                    Some(card)
                }
            });
            // A starting deck may hold copies of one card, as a shared pile may.
            for name in names {
                ident(name, &at, diags);
            }
        }
    }
}

fn distinct<'a>(
    names: impl Iterator<Item = Option<&'a Value>>,
    path: &str,
    message: &str,
    diags: &mut Vec<Diagnostic>,
) {
    let mut seen = BTreeSet::new();
    for name in names {
        if !seen.insert(ident(name, path, diags)) {
            diags.push(diag(path, message));
        }
    }
}

/// An offer is shown before the target is chosen, so a guard cannot read its piles or numbers.
fn mentions_opposed(node: &Value, kind: &str) -> bool {
    match node {
        Value::Object(map) => {
            !map.contains_key("lit")
                && (map
                    .get("ref")
                    .and_then(Value::as_str)
                    .is_some_and(|name| name.starts_with(kind))
                    || map.values().any(|value| mentions_opposed(value, kind)))
        }
        Value::Array(rows) => rows.iter().any(|row| mentions_opposed(row, kind)),
        _ => false,
    }
}

fn is_int(value: &Value) -> bool {
    value.as_i64().is_some() || value.as_u64().is_some()
}

/// A summed total has to reach something: a comparison, a branch, a resource, a
/// declared output, or another roll. Storing it under a name does not use it.
/// A procedure that only rolls shows its total to the table.
fn refuse_sum_without_difficulty(proc: &Value, path: &str, diags: &mut Vec<Diagnostic>) {
    let steps = proc.get("steps").and_then(Value::as_array);
    let steps = steps.map(Vec::as_slice).unwrap_or(&[]);
    if count_steps(steps) < 2 {
        return;
    }
    let mut flow = RollFlow::default();
    for out in proc
        .get("outputs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(name) = out.get("name").and_then(Value::as_str) {
            flow.used.insert(name.to_string());
        }
    }
    collect_roll_flow(steps, path, &mut flow);
    // A name built from another name passes its use back to what it was built from.
    let mut grew = true;
    while grew {
        grew = false;
        for (name, refs) in &flow.stored {
            if flow.used.contains(name) {
                for item in refs {
                    grew |= flow.used.insert(item.clone());
                }
            }
        }
    }
    for (at, name) in &flow.rolls {
        let part = format!("{name}.");
        if !flow
            .used
            .iter()
            .any(|item| item == name || item.starts_with(&part))
        {
            diags.push(diag(
                at,
                "a sum roll without a difficulty needs a comparison or another use for its total",
            ));
        }
    }
}

/// Steps that keep a player action from ever being offered, each reported once.
///
/// The table refuses these whatever the seat holds, so the author hears of them
/// before publishing. A procedure only the GM runs may still roll in private.
pub fn unplayable(document: &Value) -> Vec<Diagnostic> {
    let all = rows(document, "procedures");
    let mut wanted: Vec<&str> = all
        .iter()
        .filter(|row| row["player_action"] == true)
        .filter_map(|row| row["id"].as_str())
        .collect();
    let mut seen = BTreeSet::new();
    let mut diags = Vec::new();
    while let Some(id) = wanted.pop() {
        if !seen.insert(id) {
            continue;
        }
        for row in all.iter().filter(|row| row["id"] == id) {
            let steps = row["steps"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            let at = format!("procedures.{id}.steps");
            unplayable_steps(document, steps, &at, &mut wanted, &mut diags);
        }
    }
    named_targets(document, &mut diags);
    diags
}

fn unplayable_steps<'a>(
    document: &Value,
    steps: &'a [Value],
    path: &str,
    wanted: &mut Vec<&'a str>,
    diags: &mut Vec<Diagnostic>,
) {
    for (index, step) in steps.iter().enumerate() {
        let at = format!("{path}.{index}");
        if step["visibility"]
            .as_str()
            .is_some_and(|who| who != "public")
        {
            diags.push(diag(
                &format!("{at}.visibility"),
                "a player cannot use an action with a private step. Show this step to everyone",
            ));
        }
        let refused = match step["op"].as_str() {
            // A built-in family's own calls run on its table, not from this document.
            Some("roll") if step["instrument"] != "family" => {
                crate::offers::check_roll(document, step).err()
            }
            Some("reroll") => crate::offers::check_reroll(steps, step).err(),
            _ => None,
        };
        match refused.as_deref() {
            Some("Invalid action dice") => diags.push(diag(
                &format!("{at}.instrument"),
                "this die cannot be rolled. Give each face a value and a weight of at least 1",
            )),
            Some(message) => diags.push(diag(&at, message)),
            None => {}
        }
        if matches!(step["op"].as_str(), Some("call" | "wait")) {
            wanted.extend(step["procedure"].as_str());
        }
        for key in NESTED_STEPS {
            if let Some(nested) = step[key].as_array() {
                unplayable_steps(document, nested, &format!("{at}.{key}"), wanted, diags);
            }
        }
    }
}

#[derive(Default)]
struct RollFlow {
    rolls: Vec<(String, String)>,
    stored: Vec<(String, BTreeSet<String>)>,
    used: BTreeSet<String>,
}

const NESTED_STEPS: [&str; 4] = ["steps", "then", "else", "body"];

fn count_steps(steps: &[Value]) -> usize {
    steps
        .iter()
        .map(|step| {
            1 + NESTED_STEPS
                .iter()
                .filter_map(|key| step.get(*key).and_then(Value::as_array))
                .map(|nested| count_steps(nested))
                .sum::<usize>()
        })
        .sum()
}

fn collect_roll_flow(steps: &[Value], path: &str, flow: &mut RollFlow) {
    for (index, step) in steps.iter().enumerate() {
        let at = format!("{path}.{index}");
        let op = step.get("op").and_then(Value::as_str).unwrap_or("");
        let mut refs = BTreeSet::new();
        for (key, value) in step.as_object().into_iter().flatten() {
            match value.as_array() {
                Some(nested) if NESTED_STEPS.contains(&key.as_str()) => {
                    collect_roll_flow(nested, &format!("{at}.{key}"), flow);
                }
                _ => refs_in(value, &mut refs),
            }
        }
        if op == "roll" {
            let family = step.get("instrument").and_then(Value::as_str) == Some("family");
            let mode = step.get("mode").and_then(Value::as_str);
            // A kept roll is there for a later action to read.
            let kept = !matches!(
                step.get("lifetime").and_then(Value::as_str),
                None | Some("temporary")
            );
            if matches!(mode, None | Some("sum"))
                && step.get("against").is_none()
                && !family
                && !kept
            {
                let name = step.get("as").and_then(Value::as_str).unwrap_or("");
                flow.rolls.push((at, name.to_string()));
            }
        }
        // These take the roll by name and show what they found as their own result.
        if matches!(op, "read" | "reroll") {
            flow.used
                .extend(step.get("roll").and_then(Value::as_str).map(str::to_string));
        }
        // These pick from the dice of a roll.
        if matches!(op, "gather" | "select") {
            let dice = crate::selection::sources(&step["from"]).into_iter();
            let dice = dice.filter_map(|source| source.strip_prefix("roll."));
            flow.used.extend(dice.map(str::to_string));
        }
        match step.get("name").and_then(Value::as_str) {
            Some(name) if op == "set" => flow.stored.push((name.to_string(), refs)),
            _ => flow.used.extend(refs),
        }
    }
}

fn refs_in(node: &Value, out: &mut BTreeSet<String>) {
    match node {
        Value::Object(map) => {
            if let Some(name) = map.get("ref").and_then(Value::as_str) {
                out.insert(name.to_string());
            }
            if let Some(name) = map.get("read").and_then(Value::as_str) {
                out.insert(name.to_string());
            }
            for value in map.values() {
                refs_in(value, out);
            }
        }
        Value::Array(rows) => {
            for row in rows {
                refs_in(row, out);
            }
        }
        _ => {}
    }
}

fn diag(path: &str, message: &str) -> Diagnostic {
    Diagnostic::error(path, INVALID, message)
}
