//! Characters made together at one table.
//!
//! Some of a form is shared: points the whole party spends from, a choice that
//! only one of them may have, and who each of them knows. Dice that are thrown
//! once give the same faces however often a player asks, so a number nobody
//! likes cannot be thrown away.

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::creation_plan;

fn rows<'a>(node: &'a Value, key: &str) -> &'a [Value] {
    node[key].as_array().map_or(&[], Vec::as_slice)
}

fn word<'a>(node: &'a Value, key: &str) -> &'a str {
    node[key].as_str().unwrap_or("").trim()
}

fn named<'a>(node: &'a Value, key: &str) -> &'a str {
    Some(word(node, "label"))
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| word(node, key))
}

/// Whether some of the dice on this form are thrown once.
pub(crate) fn keeps_dice(plan: &Value) -> bool {
    rows(plan, "sections").iter().any(|row| row["once"] == true)
}

/// The seat of a row of the party. One without an id goes by its name.
fn seated(row: &Value) -> &str {
    match word(row, "id") {
        "" => word(row, "name"),
        id => id,
    }
}

/// The form this seat fills in, with everyone else at the table on it.
pub(crate) fn plan_for(campaign: &Value, seat: &str) -> Value {
    let mut plan = campaign["making"]["plan"].clone();
    let party = rows(&campaign["scenario"], "party")
        .iter()
        .filter_map(|row| {
            let id = seated(row);
            (id != seat).then(|| json!({"id": id, "label": named(row, "name")}))
        });
    let party: Vec<Value> = party.collect();
    let factions = rows(&campaign["document"]["journeys"], "factions").iter();
    let factions: Vec<Value> = factions
        .map(|row| json!({"id": row["id"], "label": row["label"]}))
        .collect();
    // Reading a part that is missing must not make one.
    let sections = plan.get_mut("sections").and_then(Value::as_array_mut);
    let fields = sections
        .into_iter()
        .flatten()
        .filter_map(|row| row["fields"].as_array_mut());
    for field in fields.flatten().filter(|row| row["type"] == "choice") {
        field["options"] = match word(field, "from") {
            "party" => json!(party),
            "factions" => json!(factions),
            _ => continue,
        };
    }
    plan
}

/// The same faces each time for one seat and one part of the form.
pub(crate) fn dice<'a>(
    campaign: &Value,
    seat: &'a str,
    part: &'a str,
) -> impl FnMut(i64, i64) -> i64 + 'a {
    let seed = campaign["seed"].as_i64();
    let seed = seed.or_else(|| campaign["making"]["dice"].as_i64());
    let seed = seed.unwrap_or(1);
    let mut thrown = 0u64;
    let mut face = move |sides: i64| {
        let sides = u64::try_from(sides).unwrap_or(1).max(1);
        // The few numbers past the last whole round of faces are thrown again.
        let fair = u64::MAX - u64::MAX % sides;
        loop {
            thrown += 1;
            let text = json!([seed, seat, part, thrown]).to_string();
            let hash = Sha256::digest(text.as_bytes());
            let drawn = hash[..8]
                .iter()
                .fold(0u64, |sum, byte| (sum << 8) | u64::from(*byte));
            if drawn < fair {
                return i64::try_from(drawn % sides).unwrap_or(0) + 1;
            }
        }
    };
    move |count, sides| (0..count).map(|_| face(sides)).sum()
}

/// Where a throw for this part is written on the sheet. The copy is the one
/// that stays as it fell when a player may move the numbers about.
fn falls(section: &Value) -> Vec<&str> {
    if section["dice"].is_object() {
        let copy = word(section, "copies");
        return vec![if copy.is_empty() {
            word(section, "key")
        } else {
            copy
        }];
    }
    let fields = rows(section, "fields").iter();
    fields
        .filter(|field| field["dice"].is_object())
        .map(|field| word(field, "key"))
        .collect()
}

fn at<'a>(sheet: &'a Value, path: &str) -> &'a Value {
    path.split('.').fold(sheet, |node, part| &node[part])
}

/// How the dice of one part stand on this sheet.
#[derive(PartialEq)]
enum Thrown {
    /// Another way of making a character was picked, so none are needed.
    Spare,
    Kept,
    Wrong,
}

fn stands(campaign: &Value, seat: &str, plan: &Value, section: &Value, sheet: &Value) -> Thrown {
    let marks = &section["marks"];
    let marked = word(marks, "key");
    if !marked.is_empty() && *at(sheet, marked) != marks["set"] {
        return Thrown::Spare;
    }
    if !creation_plan::applies(&section["dice"], sheet) {
        return Thrown::Spare;
    }
    let part = word(section, "id");
    let Ok(fell) = creation_plan::roll(plan, sheet, part, dice(campaign, seat, part)) else {
        return Thrown::Spare;
    };
    let keys = falls(section).into_iter();
    let wrong = keys.filter(|key| at(&fell, key) != at(sheet, key)).count();
    match wrong {
        0 => Thrown::Kept,
        _ => Thrown::Wrong,
    }
}

/// What the others at the table have already made.
fn others<'a>(campaign: &'a Value, seat: &str) -> Vec<(&'a str, &'a Value)> {
    let made = &campaign["progress"]["characters"];
    let party = rows(&campaign["scenario"], "party").iter();
    party
        .filter(|row| {
            let id = seated(row);
            id != seat && !made[id].is_null()
        })
        .map(|row| (word(row, "name"), row))
        .collect()
}

/// A value as the sheet keeps it: one answer, or each line that was picked.
fn held(sheet: &Value, key: &str) -> Vec<String> {
    match at(sheet, key) {
        Value::String(text) if !text.trim().is_empty() => vec![text.trim().into()],
        Value::Array(lines) => {
            let lines = lines.iter().filter_map(Value::as_str);
            lines.map(|line| line.trim().to_string()).collect()
        }
        _ => Vec::new(),
    }
}

/// Add what the dice and the rest of the table make wrong to a draft.
pub(crate) fn judge(campaign: &Value, seat: &str, plan: &Value, draft: &Value, read: &mut Value) {
    let once = rows(plan, "sections").iter();
    let once = once.filter(|section| section["once"] == true);
    let wrong =
        once.filter(|section| stands(campaign, seat, plan, section, draft) == Thrown::Wrong);
    let say = |section: &Value| {
        format!(
            "{}: roll, and keep what the dice give.",
            word(section, "title")
        )
    };
    add(read, wrong.map(say).collect());
    share(campaign, seat, plan, read);
}

fn add(read: &mut Value, wrong: Vec<String>) {
    if wrong.is_empty() {
        return;
    }
    read["ok"] = json!(false);
    if let Some(issues) = read["issues"].as_array_mut() {
        issues.extend(wrong.into_iter().map(Value::String));
    }
}

/// Add what the others at the table leave no room for.
pub(crate) fn share(campaign: &Value, seat: &str, plan: &Value, read: &mut Value) {
    let mut wrong: Vec<String> = Vec::new();
    let others = others(campaign, seat);
    let sole = rows(plan, "sections").iter().flat_map(|section| {
        let fields = rows(section, "fields").iter();
        fields.chain(std::iter::once(section))
    });
    for part in sole.filter(|part| part["sole"] == true) {
        let key = word(part, "key");
        for mine in held(&read["sheet"], key) {
            let taken = others
                .iter()
                .find(|(_, row)| held(row, key).contains(&mine));
            if let Some((name, _)) = taken {
                let shown = rows(part, "options").iter().find(|row| row["id"] == *mine);
                let shown = shown.map_or(mine.as_str(), |row| named(row, "id"));
                wrong.push(format!("{name} already has {shown}."));
            }
        }
    }
    let spent: Vec<Value> = others
        .iter()
        .map(|(_, row)| creation_plan::check(plan, row)["budgets"].take())
        .collect();
    for budget in read["budgets"].as_array_mut().into_iter().flatten() {
        if budget["party"] != true {
            continue;
        }
        let same =
            |row: &&Value| row["section"] == budget["section"] && row["label"] == budget["label"];
        let rows = spent.iter().filter_map(|rows| rows.as_array()).flatten();
        let gone: i64 = rows
            .filter(same)
            .filter_map(|row| row["used"].as_i64())
            .sum();
        let (used, whole) = (&budget["used"], &budget["total"]);
        let left = whole.as_i64().unwrap_or(0).saturating_sub(gone).max(0);
        if gone > 0 && used.as_i64().unwrap_or(0) > left {
            let label = word(budget, "label");
            wrong.push(format!("{label}: the others have left {left} of {whole}."));
        }
        budget["total"] = json!(left);
    }
    add(read, wrong);
}

/// A part whose dice have fallen has nothing more to roll.
pub(crate) fn settle(campaign: &Value, seat: &str, plan: &Value, draft: &Value, form: &mut Value) {
    for shown in form["sections"].as_array_mut().into_iter().flatten() {
        let mut sections = rows(plan, "sections").iter();
        let section = sections.find(|row| row["id"] == shown["id"] && row["once"] == true);
        let kept =
            section.is_some_and(|row| stands(campaign, seat, plan, row, draft) == Thrown::Kept);
        if let Some(shown) = shown.as_object_mut().filter(|_| kept) {
            shown.remove("roll");
        }
    }
}

/// What is wrong with the shared parts of a form.
pub(crate) fn faults(plan: &Value) -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    for (index, section) in rows(plan, "sections").iter().enumerate() {
        let path = format!("creation.sections.{index}");
        if section["once"] == true && falls(section).is_empty() {
            out.push((
                format!("{path}.once"),
                "there are no dice here to roll once",
            ));
        }
        let none = Map::new();
        let keys = section.as_object().unwrap_or(&none);
        if keys.contains_key("sole") && word(section, "kind") != "picks" {
            out.push((
                format!("{path}.sole"),
                "only a choice can be kept to one character",
            ));
        }
        for (at, field) in rows(section, "fields").iter().enumerate() {
            let from = word(field, "from");
            if !from.is_empty() && !["party", "factions"].contains(&from) {
                out.push((
                    format!("{path}.fields.{at}.from"),
                    "choose the other characters or the factions",
                ));
            }
        }
    }
    out
}
