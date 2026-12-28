//! Character creation checks. A draft is judged by the ruleset's creation
//! template. Catalogue names stay in [`crate::catalogues`].

use crate::catalogues;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

#[path = "creation_schema.rs"]
mod schema_build;
pub use schema_build::{premades, schema};

type FitdPlaybook = (
    &'static str,
    Vec<(&'static str, i64)>,
    &'static [&'static str],
    &'static str,
);
type OsrClass = (
    &'static str,
    i64,
    &'static [&'static str],
    &'static [(&'static str, i64)],
    [i64; 5],
    &'static [&'static str],
);
type PercentileOccupation = (String, String, (i64, i64), Vec<String>);
type PercentileOccupationRow = (
    &'static str,
    &'static str,
    (i64, i64),
    &'static [&'static str],
);
type FourthRace = (
    &'static str,
    &'static [&'static str],
    i64,
    Vec<(&'static str, i64)>,
    &'static [&'static str],
);
type FourthClass = (
    &'static str,
    i64,
    i64,
    &'static [(&'static str, i64)],
    Vec<&'static str>,
    Vec<&'static str>,
    i64,
    &'static str,
    Option<&'static str>,
    &'static [&'static str],
);
type FifthRace = (
    &'static str,
    &'static [(&'static str, i64)],
    i64,
    &'static [&'static str],
    &'static [&'static str],
);
type FifthClass = (
    &'static str,
    i64,
    &'static [&'static str],
    i64,
    Vec<&'static str>,
    &'static str,
    &'static [&'static str],
    bool,
);

struct Check {
    sheet: Map<String, Value>,
    issues: Vec<String>,
    budgets: Vec<Value>,
}

impl Check {
    fn new(draft: &Value) -> Self {
        let sheet = draft.as_object().cloned().unwrap_or_default();
        Self {
            sheet,
            issues: vec![],
            budgets: vec![],
        }
    }

    fn issue(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !self.issues.iter().any(|row| row == &text) {
            self.issues.push(text);
        }
    }

    fn budget(&mut self, label: &str, used: f64, total: f64, section: &str) {
        let used_n = num_json(used);
        let total_n = num_json(total);
        self.budgets.push(json!({
            "label": label,
            "used": used_n,
            "total": total_n,
            "section": section,
        }));
        if used > total {
            self.issue(format!(
                "{label}: {} spent of {}.",
                fmt_num(used),
                fmt_num(total)
            ));
        } else if used < total {
            self.issue(format!(
                "{label}: {} still to spend.",
                fmt_num(total - used)
            ));
        }
    }

    fn to_value(&self) -> Value {
        json!({
            "ok": self.issues.is_empty(),
            "sheet": Value::Object(self.sheet.clone()),
            "issues": self.issues,
            "budgets": self.budgets,
        })
    }
}

struct Rng {
    state: u64,
}

impl Rng {
    fn seeded(seed: u64) -> Self {
        Self { state: seed | 1 }
    }

    fn entropy() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);
        Self::seeded(nanos ^ 0x9e37_79b9_7f4a_7c15)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    fn randint(&mut self, low: i64, high: i64) -> i64 {
        let span = (high - low + 1) as u64;
        low + (self.next_u64() % span) as i64
    }
}

fn num_json(value: f64) -> Value {
    if value.fract() == 0.0 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

fn fmt_num(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

fn as_int(value: Option<&Value>, default: i64) -> i64 {
    match value {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|n| i64::try_from(n).ok()))
            .or_else(|| number.as_f64().map(|n| n as i64))
            .unwrap_or(default),
        Some(Value::String(text)) => text.trim().parse().unwrap_or(default),
        Some(Value::Bool(flag)) => i64::from(*flag),
        _ => default,
    }
}

fn sheet_str(sheet: &Map<String, Value>, key: &str) -> String {
    match sheet.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(other) if !other.is_null() => other.to_string().trim_matches('"').to_string(),
        _ => String::new(),
    }
}

fn ratings(sheet: &Map<String, Value>, key: &str) -> BTreeMap<String, i64> {
    let mut out = BTreeMap::new();
    if let Some(Value::Object(raw)) = sheet.get(key) {
        for (name, value) in raw {
            if name.trim().is_empty() {
                continue;
            }
            out.insert(name.clone(), as_int(Some(value), 0));
        }
    }
    out
}

fn text_list(sheet: &Map<String, Value>, key: &str) -> Vec<String> {
    let raw = sheet.get(key);
    let items: Vec<Value> = match raw {
        Some(Value::String(text)) => text
            .lines()
            .map(|line| Value::String(line.to_string()))
            .collect(),
        Some(Value::Array(rows)) => rows.clone(),
        _ => return vec![],
    };
    let mut out = vec![];
    for item in items {
        let line = match item {
            Value::Object(map) => map
                .get("name")
                .or_else(|| map.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            Value::String(text) => text,
            Value::Null => String::new(),
            other => other.to_string().trim_matches('"').to_string(),
        };
        let line = line.trim().to_string();
        if !line.is_empty() {
            out.push(line);
        }
    }
    out
}

fn need_name(check: &mut Check, noun: &str) {
    if sheet_str(&check.sheet, "name").trim().is_empty() {
        check.issue(format!("Name your {noun}."));
    }
}

fn article(noun: &str) -> &'static str {
    match noun.chars().next().map(|c| c.to_ascii_lowercase()) {
        Some('a' | 'e' | 'i' | 'o' | 'u') => "an",
        _ => "a",
    }
}

fn check_choice(check: &mut Check, key: &str, options: &[&str], label: &str) -> bool {
    let value = sheet_str(&check.sheet, key).trim().to_string();
    let noun = label.to_lowercase();
    let article = article(&noun);
    if value.is_empty() {
        check.issue(format!("Choose {article} {noun}."));
        return false;
    }
    if !options.iter().any(|option| *option == value) {
        check.issue(format!("{value} is not {article} {noun} in these rules."));
        return false;
    }
    true
}

fn check_ratings(
    check: &mut Check,
    key: &str,
    names: &[String],
    low: i64,
    high: i64,
    label: &str,
) -> BTreeMap<String, i64> {
    let rated = ratings(&check.sheet, key);
    for name in rated.keys() {
        if !names.iter().any(|row| row == name) {
            check.issue(format!(
                "{name} is not one of the {}.",
                label.to_lowercase()
            ));
        }
    }
    let mut out = BTreeMap::new();
    for name in names {
        let value = *rated.get(name).unwrap_or(&low);
        if value < low || value > high {
            check.issue(format!(
                "{name} must be {low}–{high} at creation (it is {value})."
            ));
        }
        out.insert(name.clone(), value);
    }
    out
}

fn creation_rules(profile: &Value) -> Map<String, Value> {
    let mut merged = profile
        .get("rules")
        .and_then(|rules| rules.get("creation"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(own) = profile.get("creation").and_then(Value::as_object) {
        for (key, value) in own {
            merged.insert(key.clone(), value.clone());
        }
    }
    merged
}

fn profile_rules(profile: &Value) -> Map<String, Value> {
    profile
        .get("rules")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(rows)) => rows
            .iter()
            .filter_map(|row| row.as_str().map(str::to_string))
            .filter(|row| !row.trim().is_empty())
            .collect(),
        _ => vec![],
    }
}

fn map_i64(map: BTreeMap<String, i64>) -> Value {
    let mut out = Map::new();
    for (key, value) in map {
        out.insert(key, json!(value));
    }
    Value::Object(out)
}

fn strings_json(rows: &[String]) -> Value {
    json!(rows)
}

/// Check a builder draft, rolling a section first when asked.
pub fn check_draft(profile: &Value, sheet: &Value, roll: Option<&str>) -> (Value, Value) {
    let mut draft = if sheet.is_object() {
        sheet.clone()
    } else {
        json!({})
    };
    let mut result = check(profile, &draft, None, &mut Rng::entropy());
    if let Some(roll) = roll.filter(|name| !name.is_empty()) {
        let rolled = check(profile, &draft, Some(roll), &mut Rng::entropy());
        if let (Some(rolled_sheet), Some(result_sheet)) = (
            rolled.get("sheet").and_then(Value::as_object),
            result.get("sheet").and_then(Value::as_object),
        ) {
            if let Some(map) = draft.as_object_mut() {
                for (key, value) in rolled_sheet {
                    if result_sheet.get(key) != Some(value) {
                        map.insert(key.clone(), value.clone());
                    }
                }
            }
        }
        result = check(profile, &draft, None, &mut Rng::entropy());
    }
    (draft, result)
}

/// A ruleset's authored characters, each rules-checked, with unique ids.
pub fn own_characters(profile: &Value, rows: &Value) -> Result<Value, String> {
    let Some(list) = rows.as_array() else {
        return Err("A ruleset can keep up to 24 characters.".into());
    };
    if list.len() > 24 {
        return Err("A ruleset can keep up to 24 characters.".into());
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for row in list {
        let Some(map) = row.as_object() else {
            return Err("Each character must be a sheet.".into());
        };
        let mut draft = Map::new();
        for (key, value) in map {
            if key != "id" {
                draft.insert(key.clone(), value.clone());
            }
        }
        let draft_value = Value::Object(draft.clone());
        let (_, result) = check_draft(profile, &draft_value, None);
        let name = result
            .pointer("/sheet/name")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .unwrap_or("A character");
        if result.get("ok") != Some(&json!(true)) {
            let issue = result
                .get("issues")
                .and_then(Value::as_array)
                .and_then(|rows| rows.first())
                .and_then(Value::as_str)
                .unwrap_or("not finished.");
            return Err(format!("{name}: {issue}"));
        }
        let seed = row
            .get("id")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .unwrap_or(name);
        let mut pid = character_slug(seed);
        while seen.contains(&pid) {
            pid.push_str("-2");
        }
        seen.insert(pid.clone());
        draft.insert("id".into(), json!(pid));
        out.push(Value::Object(draft));
    }
    Ok(Value::Array(out))
}

/// The builder library: schema plus shipped and authored premades.
pub fn character_library(profile: &Value, schema: &Value, shipped_drafts: &[Value]) -> Value {
    let own = profile
        .get("characters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    json!({
        "schema": schema,
        "shipped": library_rows(profile, shipped_drafts),
        "own": library_rows(profile, &own),
    })
}

fn library_rows(profile: &Value, drafts: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for draft in drafts {
        if !draft.is_object() {
            continue;
        }
        let (_, result) = check_draft(profile, draft, None);
        let sheet = result.get("sheet").cloned().unwrap_or_else(|| json!({}));
        let name = sheet
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let seed = draft
            .get("id")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| character_slug(&name));
        let mut pid = if seed.is_empty() {
            "character".into()
        } else {
            seed
        };
        while seen.contains(&pid) {
            pid.push_str("-2");
        }
        seen.insert(pid.clone());
        let concept = ["concept", "occupation", "class", "playbook", "clan"]
            .into_iter()
            .find_map(|key| {
                sheet
                    .get(key)
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
                    .map(str::to_string)
            })
            .unwrap_or_default();
        let mut stored = draft.as_object().cloned().unwrap_or_default();
        stored.remove("id");
        out.push(json!({
            "id": pid,
            "name": if name.is_empty() { pid.clone() } else { name },
            "concept": concept,
            "draft": stored,
            "sheet": sheet,
        }));
    }
    out
}

fn character_slug(text: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in text.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            dash = false;
        } else if !out.is_empty() && !dash {
            out.push('-');
            dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    let clipped: String = trimmed.chars().take(40).collect();
    if clipped.is_empty() {
        "character".into()
    } else {
        clipped
    }
}

fn check(profile: &Value, draft: &Value, roll: Option<&str>, rng: &mut Rng) -> Value {
    let mut result = match catalogues::creation_kind(profile) {
        catalogues::CreationKind::Dice => check_dice(profile, draft),
        catalogues::CreationKind::Percentile => check_percentile(profile, draft, roll, rng),
        catalogues::CreationKind::Ember => check_ember(profile, draft),
        catalogues::CreationKind::Ore => check_ore(profile, draft),
        catalogues::CreationKind::Fitd => check_fitd(profile, draft),
        catalogues::CreationKind::Gumshoe => check_gumshoe(profile, draft),
        catalogues::CreationKind::Osr => check_osr(profile, draft, roll, rng),
        catalogues::CreationKind::Tiny => check_tiny(profile, draft),
        catalogues::CreationKind::Icrpg => check_icrpg(profile, draft),
        catalogues::CreationKind::Gurps => check_gurps(profile, draft),
        catalogues::CreationKind::D20 => check_d20(profile, draft),
        catalogues::CreationKind::Fourth => check_fourth(profile, draft),
        catalogues::CreationKind::Fifth => check_fifth(profile, draft),
        catalogues::CreationKind::Fate => check_fate(profile, draft),
        catalogues::CreationKind::Storyteller => check_storyteller(profile, draft),
        catalogues::CreationKind::Amber => check_amber(profile, draft),
        catalogues::CreationKind::Quorum => check_quorum(profile, draft),
        catalogues::CreationKind::Pool => check_pool(profile, draft),
        catalogues::CreationKind::Written => check_written(profile, draft),
    };
    let name = sheet_str(&result.sheet, "name").trim().to_string();
    result.sheet.insert("name".into(), json!(name));
    result.to_value()
}

fn check_written(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "character");
    for key in ["traits", "drives", "gear"] {
        let rows = text_list(&result.sheet, key);
        result.sheet.insert(key.into(), strings_json(&rows));
    }
    if text_list(&result.sheet, "traits").is_empty() {
        result.issue("Give them at least one trait.");
    }
    written_limits(profile, &mut result);
    result
}

fn whole_int(value: Option<&Value>, default: i64) -> i64 {
    match value {
        Some(Value::Number(number)) if number.as_i64().is_some() => number.as_i64().unwrap(),
        _ => default,
    }
}

fn written_limits(profile: &Value, result: &mut Check) {
    let Some(spec) = profile.get("character").and_then(Value::as_object) else {
        return;
    };
    let mut spent = 0;
    if let Some(fields) = spec.get("fields").and_then(Value::as_array) {
        for field in fields {
            let Some(field) = field.as_object() else {
                continue;
            };
            let name = field
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if name.is_empty() {
                continue;
            }
            let low = whole_int(field.get("min"), 0);
            let high = whole_int(field.get("max"), low);
            let value = match result.sheet.get(&name) {
                Some(Value::Number(number)) if number.as_i64().is_some() => {
                    number.as_i64().unwrap()
                }
                _ => whole_int(field.get("initial"), low),
            };
            if value < low || value > high {
                result.issue(format!("{name} is outside {low}–{high}."));
            }
            spent += value;
        }
    }
    if let Some(tracks) = spec.get("tracks").and_then(Value::as_array) {
        for track in tracks {
            let Some(track) = track.as_object() else {
                continue;
            };
            let name = track
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if name.is_empty() {
                continue;
            }
            let Some(Value::Number(number)) = result.sheet.get(&name) else {
                continue;
            };
            let Some(value) = number.as_i64() else {
                continue;
            };
            let low = whole_int(track.get("min"), 0);
            let high = whole_int(track.get("max"), low);
            if value < low || value > high {
                result.issue(format!("{name} is outside {low}–{high}."));
            }
        }
    }
    if let Some(budget) = spec.get("budget").and_then(Value::as_i64) {
        if spent > budget {
            result.issue(format!("Creation budget: {spent} spent of {budget}."));
        }
    }
    let gear = result
        .sheet
        .get("gear")
        .and_then(Value::as_array)
        .map(|rows| rows.len())
        .unwrap_or(0);
    if let Some(loadout) = spec.get("loadout").and_then(Value::as_i64) {
        if gear as i64 > loadout {
            result.issue(format!("Loadout: {gear} carried of {loadout}."));
        }
    }
}

fn rule_int(rules: &Map<String, Value>, key: &str, default: i64) -> i64 {
    if rules.get(key).is_none() {
        return default;
    }
    as_int(rules.get(key), default)
}

fn dice_shape(rules: &Map<String, Value>) -> (i64, i64, i64, i64) {
    (
        rule_int(rules, "die_count", 4).max(1),
        rule_int(rules, "die_sides", 4).max(1),
        rule_int(rules, "face_cap", 1).max(1),
        rule_int(rules, "point_budget", 10).max(0),
    )
}

fn allowed_attributes(rules: &Map<String, Value>) -> Vec<String> {
    let tuned = string_list(rules.get("attributes"));
    if !tuned.is_empty() {
        return tuned;
    }
    catalogues::creation_dice_attributes()
        .iter()
        .map(|name| (*name).to_string())
        .collect()
}

fn normalise_face(face: &Value) -> BTreeMap<String, i64> {
    match face {
        Value::Null | Value::Bool(false) => BTreeMap::new(),
        Value::Number(number) if number.as_i64() == Some(0) => BTreeMap::new(),
        Value::String(text)
            if text.trim().is_empty() || text.trim().eq_ignore_ascii_case("blank") =>
        {
            BTreeMap::new()
        }
        Value::Object(map) if map.is_empty() => BTreeMap::new(),
        Value::Object(map) => map
            .iter()
            .map(|(key, value)| (key.clone(), as_int(Some(value), 0)))
            .collect(),
        _ => BTreeMap::new(),
    }
}

fn validate_character_dice(dice: &[Value], rules: &Map<String, Value>) -> Vec<String> {
    let (count, sides, cap, budget) = dice_shape(rules);
    let attrs = allowed_attributes(rules);
    let mut issues = vec![];
    if dice.len() as i64 != count {
        issues.push(if count != 1 {
            format!("a level-1 character has exactly {count} dice")
        } else {
            "a level-1 character has exactly one die".into()
        });
    }
    let mut total = 0;
    for (i, die) in dice.iter().enumerate() {
        let Some(die) = die.as_object() else {
            issues.push(format!("die {} is not a mapping", i + 1));
            continue;
        };
        let faces = die
            .get("faces")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if faces.len() as i64 != sides {
            issues.push(format!("die {} must have {sides} faces", i + 1));
        }
        for (j, face) in faces.iter().enumerate() {
            let norm = normalise_face(face);
            let pts: i64 = norm.values().sum();
            total += pts;
            if pts > cap {
                issues.push(format!(
                    "die {} face {} has {pts} points, over the cap of {cap}",
                    i + 1,
                    j + 1
                ));
            }
            for (attr, val) in &norm {
                if !attrs.iter().any(|name| name == attr) {
                    issues.push(format!(
                        "die {} face {} uses unknown attribute '{attr}'",
                        i + 1,
                        j + 1
                    ));
                }
                if *val < 0 {
                    issues.push(format!(
                        "die {} face {} gives negative points",
                        i + 1,
                        j + 1
                    ));
                }
            }
        }
    }
    if dice.len() as i64 == count && total != budget {
        issues.push(format!("face points must total {budget}, not {total}"));
    }
    issues
}

fn proficiency_from_dice(dice: &[Value]) -> HashMap<String, i64> {
    let mut totals = HashMap::new();
    for die in dice {
        let faces = die
            .get("faces")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for face in faces {
            let shown: BTreeSet<String> = normalise_face(&face)
                .into_iter()
                .filter(|(_, pts)| *pts > 0)
                .map(|(attr, _)| attr)
                .collect();
            for attr in shown {
                *totals.entry(attr).or_insert(0) += 1;
            }
        }
    }
    totals
}

fn check_dice(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "character");
    let rules = profile_rules(profile);
    let dice = result
        .sheet
        .get("dice")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let problems = validate_character_dice(&dice, &rules);
    for problem in &problems {
        result.issue(format!("Dice: {problem}."));
    }
    let mut stored = dice.clone();
    if problems.is_empty() {
        stored = dice
            .iter()
            .map(|die| {
                let id = die
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("die")
                    .to_string();
                let faces = die
                    .get("faces")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|face| {
                        let mut map = Map::new();
                        for (key, value) in normalise_face(&face) {
                            map.insert(key, json!(value));
                        }
                        Value::Object(map)
                    })
                    .collect::<Vec<_>>();
                json!({"id": id, "faces": faces})
            })
            .collect();
        result.sheet.insert("dice".into(), json!(stored.clone()));
    }
    let prof = proficiency_from_dice(&stored);
    let mut proficiency = Map::new();
    for attr in allowed_attributes(&rules) {
        proficiency.insert(attr.clone(), json!(prof.get(&attr).copied().unwrap_or(0)));
    }
    result
        .sheet
        .insert("proficiency".into(), Value::Object(proficiency));
    let hp = as_int(result.sheet.get("hp"), 0);
    let san = as_int(result.sheet.get("sanity"), 0);
    let total = as_int(creation_rules(profile).get("vitals"), 25);
    if hp + san != total {
        result.issue(format!(
            "Health and Sanity must add to {total} (they add to {}).",
            hp + san
        ));
    }
    for (label, value) in [("Health", hp), ("Sanity", san)] {
        if value < 1 {
            result.issue(format!("{label} must be at least 1."));
        }
    }
    result.sheet.insert("max_hp".into(), json!(hp));
    result.sheet.insert("max_sanity".into(), json!(san));
    let traits = text_list(&result.sheet, "traits");
    result.sheet.insert("traits".into(), strings_json(&traits));
    result.sheet.insert("vitals_chosen".into(), json!(true));
    result
}

fn ember_weapons() -> &'static [(&'static str, &'static str, &'static str)] {
    &[
        ("Dagger", "1d4", "DEX"),
        ("Short sword", "1d6", "DEX"),
        ("Mace", "1d6", "STR"),
        ("Spear", "1d6", "STR"),
        ("Longsword", "1d8", "STR"),
        ("Warhammer", "1d8", "STR"),
        ("Shortbow", "1d6", "DEX"),
        ("Sling", "1d4", "DEX"),
        ("Staff", "1d6", "STR"),
    ]
}

fn ember_armour() -> &'static [(&'static str, i64)] {
    &[
        ("None", 0),
        ("Leather", 1),
        ("Mail", 2),
        ("Leather and shield", 2),
        ("Mail and shield", 3),
    ]
}

fn check_ember(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "adventurer");
    let abilities = {
        let named = string_list(profile.get("attributes"));
        if named.is_empty() {
            vec![
                "STR".into(),
                "DEX".into(),
                "WIS".into(),
                "INT".into(),
                "CHA".into(),
            ]
        } else {
            named
        }
    };
    let rated = check_ratings(&mut result, "abilities", &abilities, 0, 3, "Abilities");
    result
        .sheet
        .insert("abilities".into(), map_i64(rated.clone()));
    result.budget(
        "Ability points",
        rated.values().sum::<i64>() as f64,
        as_int(creation_rules(profile).get("ability_points"), 9) as f64,
        "abilities",
    );
    let weapons: Vec<&str> = ember_weapons().iter().map(|row| row.0).collect();
    let armours: Vec<&str> = ember_armour().iter().map(|row| row.0).collect();
    let weapon_ok = check_choice(&mut result, "weapon", &weapons, "Weapon");
    let armour_ok = check_choice(&mut result, "armour", &armours, "Armour");
    let weapon_name = sheet_str(&result.sheet, "weapon");
    let (die, ab) = if weapon_ok {
        ember_weapons()
            .iter()
            .find(|row| row.0 == weapon_name)
            .map(|row| (row.1, row.2))
            .unwrap_or(("1d4", "STR"))
    } else {
        ("1d4", "STR")
    };
    let modifier = *rated.get(ab).unwrap_or(&0);
    let hp = 8 + 2 * rated.get("STR").copied().unwrap_or(0);
    result.sheet.insert("max_hp".into(), json!(hp));
    result.sheet.insert("hp".into(), json!(hp));
    let armour_bonus = if armour_ok {
        ember_armour()
            .iter()
            .find(|row| row.0 == sheet_str(&result.sheet, "armour"))
            .map(|row| row.1)
            .unwrap_or(0)
    } else {
        0
    };
    result.sheet.insert(
        "ac".into(),
        json!(10 + rated.get("DEX").copied().unwrap_or(0) + armour_bonus),
    );
    result.sheet.insert("to_hit".into(), json!(modifier));
    result.sheet.insert(
        "damage".into(),
        json!(if modifier != 0 {
            format!("{die}+{modifier}")
        } else {
            die.to_string()
        }),
    );
    let gear = text_list(&result.sheet, "gear");
    result.sheet.insert("gear".into(), strings_json(&gear));
    result
}

fn check_amber(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "Amberite");
    let attrs = ["Psyche", "Strength", "Endurance", "Warfare"];
    let powers = [
        ("Pattern Imprint", 50),
        ("Logrus Mastery", 45),
        ("Trump Artistry", 40),
        ("Shape Shifting", 35),
        ("Power Words", 10),
        ("Magic Sorcery", 15),
        ("Conjuration", 20),
    ];
    let bought = ratings(&result.sheet, "ranks");
    let mut ranks = BTreeMap::new();
    let mut spent = 0i64;
    for attr in attrs {
        let level = {
            let key = format!("rank_{}", attr.to_lowercase());
            let value = sheet_str(&result.sheet, &key);
            if value.is_empty() {
                "Amber".into()
            } else {
                value
            }
        };
        let points = bought.get(attr).copied().unwrap_or(0).max(0);
        if level == "Chaos" || level == "Human" {
            if points != 0 {
                result.issue(format!(
                    "{attr} cannot be both sold to {level} rank and bid above Amber."
                ));
            }
            let sold = if level == "Chaos" { -10 } else { -25 };
            ranks.insert(attr.to_string(), sold);
            spent += sold;
        } else {
            ranks.insert(attr.to_string(), points);
            spent += points;
        }
    }
    let mut chosen = vec![];
    for line in text_list(&result.sheet, "powers") {
        let name = strip_cost_paren(&line);
        if !powers.iter().any(|row| row.0 == name) {
            result.issue(format!("{name} is not an Amber power."));
            continue;
        }
        spent += powers
            .iter()
            .find(|row| row.0 == name)
            .map(|row| row.1)
            .unwrap_or(0);
        chosen.push(name);
    }
    if chosen.iter().any(|name| name == "Pattern Imprint")
        && chosen.iter().any(|name| name == "Logrus Mastery")
    {
        result.issue("Pattern and Logrus cannot be held together.");
    }
    let mut items = vec![];
    for line in text_list(&result.sheet, "items") {
        match costed_paren(&line) {
            Some((_, cost)) => {
                items.push(line);
                spent += cost;
            }
            None => result.issue(format!("Give “{line}” its point cost, e.g. {line} (2).")),
        }
    }
    let total = as_int(creation_rules(profile).get("points"), 100);
    let stuff = total - spent;
    if stuff < -10 {
        result.issue(format!(
            "{spent} points spent; at most 10 over ({total}) as Bad Stuff."
        ));
    }
    let endurance = ranks.get("Endurance").copied().unwrap_or(0);
    result.sheet.insert("ranks".into(), map_i64(ranks));
    result.sheet.insert("powers".into(), strings_json(&chosen));
    result.sheet.insert("items".into(), strings_json(&items));
    result.sheet.insert("stuff".into(), json!(stuff));
    result.sheet.insert("points_spent".into(), json!(spent));
    let hp = (10 + endurance / 10).max(1);
    result.sheet.insert("hp".into(), json!(hp));
    result.sheet.insert("max_hp".into(), json!(hp));
    result
}

fn strip_cost_paren(line: &str) -> String {
    if let Some((name, _)) = costed_paren(line) {
        name
    } else {
        line.trim().to_string()
    }
}

fn costed_paren(line: &str) -> Option<(String, i64)> {
    let trimmed = line.trim();
    let open = trimmed.rfind('(')?;
    let close = trimmed.rfind(')')?;
    if close != trimmed.len() - 1 || open >= close {
        return None;
    }
    let cost = trimmed[open + 1..close].trim().parse().ok()?;
    Some((trimmed[..open].trim().to_string(), cost))
}

fn check_tiny(_profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "adventurer");
    let heritages = [
        ("Human", 6, ""),
        ("Fey", 6, "Bow Mastery"),
        ("Dwarf", 8, "Dark Vision"),
        ("Goblin", 4, "Goblin Agility"),
        ("Karhu", 7, "Powerful Claws"),
        ("Lizardfolk", 6, "Cold-Blooded"),
        ("Treefolk", 9, "Ancient Heart"),
    ];
    let traits = [
        "Acrobat",
        "Alchemist",
        "Armor Master",
        "Barfighter",
        "Beastspeaker",
        "Berserker",
        "Blacksmith",
        "Brawler",
        "Charismatic",
        "Cleave",
        "Dark-fighter",
        "Defender",
        "Diehard",
        "Drunken Master",
        "Dungeoneer",
        "Educated",
        "Eidetic Memory",
        "Familiar",
        "Fleet of Foot",
        "Healer",
        "Insightful",
        "Lucky",
        "Marksman",
        "Martial Artist",
        "Nimble Fingers",
        "Opportunist",
        "Perceptive",
        "Quartermaster",
        "Quick Shot",
        "Sneaky",
        "Spell Reader",
        "Spell-Touched",
        "Strong",
        "Survivalist",
        "Tough",
        "Tracker",
        "Trapmaster",
        "Vigilant",
    ];
    let groups = ["Light Melee", "Heavy Melee", "Ranged"];
    let heritage_names: Vec<&str> = heritages.iter().map(|row| row.0).collect();
    let heritage = if check_choice(&mut result, "heritage", &heritage_names, "Heritage") {
        heritages
            .iter()
            .find(|row| row.0 == sheet_str(&result.sheet, "heritage"))
            .copied()
    } else {
        None
    };
    let picked: Vec<String> = text_list(&result.sheet, "traits")
        .into_iter()
        .filter(|name| heritage.map(|row| name != row.2).unwrap_or(true))
        .collect();
    let want = if sheet_str(&result.sheet, "heritage") == "Human" {
        4
    } else {
        3
    };
    for name in &picked {
        if !traits.contains(&name.as_str()) {
            result.issue(format!("{name} is not on the Trait List."));
        }
    }
    let unique: BTreeSet<_> = picked.iter().cloned().collect();
    if unique.len() != picked.len() {
        result.issue("Traits must be unique.");
    }
    if picked.len() != want {
        result.issue(format!("Choose {want} traits ({} chosen).", picked.len()));
    }
    let mut stored = vec![];
    if let Some(row) = heritage {
        if !row.2.is_empty() {
            stored.push(row.2.to_string());
        }
    }
    stored.extend(picked.clone());
    result.sheet.insert("traits".into(), strings_json(&stored));
    let group = sheet_str(&result.sheet, "weapon_group");
    if check_choice(&mut result, "weapon_group", &groups, "Weapon group")
        && sheet_str(&result.sheet, "heritage") == "Karhu"
        && group == "Ranged"
    {
        result.issue("Karhu cannot use ranged weapons.");
    }
    result
        .sheet
        .insert("weapon_group".into(), json!(group.to_lowercase()));
    if sheet_str(&result.sheet, "mastered").trim().is_empty() {
        result.issue("Name the weapon you have Mastered.");
    }
    for (key, label) in [("trade", "family trade"), ("belief", "belief")] {
        if sheet_str(&result.sheet, key).trim().is_empty() {
            result.issue(format!("Write your {label}."));
        }
    }
    let mut hp = heritage.map(|row| row.1).unwrap_or(6);
    if picked.iter().any(|name| name == "Tough") {
        hp += 2;
    }
    result.sheet.insert("hp".into(), json!(hp));
    result.sheet.insert("max_hp".into(), json!(hp));
    result.sheet.insert(
        "focus".into(),
        json!(picked.iter().any(|name| name == "Marksman")),
    );
    let gear = text_list(&result.sheet, "gear");
    result.sheet.insert("gear".into(), strings_json(&gear));
    result
}

fn check_gumshoe(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "investigator");
    let investigative_names = [
        "Anthropology",
        "Archaeology",
        "Architecture",
        "Art History",
        "History",
        "Languages",
        "Law",
        "Occult Studies",
        "Research",
        "Trivia",
        "Bullshit Detector",
        "Bureaucracy",
        "Cop Talk",
        "Flattery",
        "Interrogation",
        "Intimidation",
        "Reassurance",
        "Streetwise",
        "Chemistry",
        "Cryptography",
        "Data Recovery",
        "Evidence Collection",
        "Forensic Accounting",
        "Forensic Pathology",
        "Photography",
    ];
    let general_names = [
        "Athletics",
        "Disguise",
        "Driving",
        "Explosive Devices",
        "Filch",
        "First Aid",
        "Health",
        "Infiltration",
        "Mechanics",
        "Preparedness",
        "Scuffling",
        "Sense Trouble",
        "Shadowing",
        "Shooting",
        "Stability",
        "Surveillance",
    ];
    let free = |name: &str| {
        if name == "Health" || name == "Stability" {
            1
        } else {
            0
        }
    };
    let inv: BTreeMap<_, _> = ratings(&result.sheet, "investigative")
        .into_iter()
        .filter(|(_, value)| *value != 0)
        .collect();
    for (name, value) in &inv {
        if !investigative_names.contains(&name.as_str()) {
            result.issue(format!("{name} is not an investigative ability."));
        }
        if *value < 0 {
            result.issue(format!("{name} cannot be negative."));
        }
    }
    result.budget(
        "Investigative points",
        inv.values().sum::<i64>() as f64,
        as_int(creation_rules(profile).get("investigative_points"), 20) as f64,
        "investigative",
    );
    let raw = ratings(&result.sheet, "general");
    let mut gen = BTreeMap::new();
    for name in general_names {
        let value = raw.get(name).copied().unwrap_or(free(name));
        if value < free(name) {
            result.issue(format!("{name} starts at {}.", free(name)));
        }
        if value != 0 {
            gen.insert(name.to_string(), value);
        }
    }
    for name in raw.keys() {
        if !general_names.contains(&name.as_str()) {
            result.issue(format!("{name} is not a general ability."));
        }
    }
    let spent: i64 = gen
        .iter()
        .map(|(name, value)| (*value - free(name)).max(0))
        .sum();
    result.budget(
        "General points",
        spent as f64,
        as_int(creation_rules(profile).get("general_points"), 60) as f64,
        "general",
    );
    let mut ordered: Vec<i64> = gen.values().copied().collect();
    ordered.sort_by(|a, b| b.cmp(a));
    if ordered.len() >= 2 && ordered[0] > 2 * ordered[1] {
        result.issue(format!(
            "Your highest general ability ({}) is more than double the next ({}).",
            ordered[0], ordered[1]
        ));
    }
    let hp = gen.get("Health").copied().unwrap_or(1);
    result.sheet.insert("investigative".into(), map_i64(inv));
    result.sheet.insert("general".into(), map_i64(gen));
    result.sheet.insert("hp".into(), json!(hp));
    result.sheet.insert("max_hp".into(), json!(hp));
    let gear = text_list(&result.sheet, "gear");
    result.sheet.insert("gear".into(), strings_json(&gear));
    result
}

fn check_quorum(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "seat");
    let role = sheet_str(&result.sheet, "role").trim().to_lowercase();
    result.sheet.insert("role".into(), json!(role));
    check_choice(
        &mut result,
        "role",
        &["composer", "critic", "scout"],
        "Role",
    );
    let stance = text_list(&result.sheet, "stance");
    if !(2..=3).contains(&stance.len()) {
        result.issue("Write two or three stance tags.");
    }
    result.sheet.insert("stance".into(), strings_json(&stance));
    let attention = as_int(creation_rules(profile).get("attention"), 3);
    result.sheet.insert("attention".into(), json!(attention));
    result
        .sheet
        .insert("refresh_attention".into(), json!(attention));
    let abilities = string_list(profile_rules(profile).get("abilities"));
    if !abilities.is_empty() {
        let rated = check_ratings(&mut result, "abilities", &abilities, 0, 3, "Abilities");
        result
            .sheet
            .insert("abilities".into(), map_i64(rated.clone()));
        result.budget(
            "Ability points",
            rated.values().sum::<i64>() as f64,
            as_int(creation_rules(profile).get("ability_points"), 6) as f64,
            "abilities",
        );
    }
    result.sheet.insert("hp".into(), json!(1));
    result.sheet.insert("max_hp".into(), json!(1));
    result
}

fn check_pool(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "character");
    let rules = creation_rules(profile);
    let profile_rules = profile_rules(profile);
    let attrs = {
        let named = string_list(profile_rules.get("attributes"));
        if !named.is_empty() {
            named
        } else {
            let named = string_list(profile.get("attributes"));
            if named.is_empty() {
                vec![
                    "Strength".into(),
                    "Agility".into(),
                    "Wits".into(),
                    "Empathy".into(),
                ]
            } else {
                named
            }
        }
    };
    let skills = {
        let named = string_list(profile_rules.get("skills"));
        if named.is_empty() {
            catalogues::creation_pool_skills()
                .iter()
                .map(|name| (*name).to_string())
                .collect()
        } else {
            named
        }
    };
    let archetypes = pool_archetypes(&rules, &attrs, &skills);
    let names: Vec<&str> = archetypes.keys().map(String::as_str).collect();
    let mut arch = None;
    if check_choice(&mut result, "archetype", &names, "Archetype") {
        arch = archetypes
            .get(&sheet_str(&result.sheet, "archetype"))
            .cloned();
    }
    let key_attr = arch.as_ref().map(|row| row.0.clone());
    let key_skills: BTreeSet<String> = arch
        .as_ref()
        .map(|row| row.1.iter().cloned().collect())
        .unwrap_or_default();
    let rated = ratings(&result.sheet, "attributes");
    let mut values = BTreeMap::new();
    for attr in &attrs {
        let value = rated.get(attr).copied().unwrap_or(2);
        let top = if Some(attr) == key_attr.as_ref() {
            5
        } else {
            4
        };
        if !(2..=top).contains(&value) {
            result.issue(format!(
                "{attr} must be 2–{top}{}.",
                if top == 5 { " (key attribute)" } else { "" }
            ));
        }
        values.insert(attr.clone(), value);
    }
    result
        .sheet
        .insert("attributes".into(), map_i64(values.clone()));
    result.budget(
        "Attribute points",
        values.values().sum::<i64>() as f64,
        as_int(rules.get("attribute_points"), 14) as f64,
        "attributes",
    );
    let rated = ratings(&result.sheet, "skills");
    let mut out = BTreeMap::new();
    for skill in &skills {
        let value = rated.get(skill).copied().unwrap_or(0);
        let top = if key_skills.contains(skill) { 3 } else { 1 };
        if !(0..=top).contains(&value) {
            result.issue(format!(
                "{skill} may be at most {top} at creation{}.",
                if top == 3 { " (archetype skill)" } else { "" }
            ));
        }
        out.insert(skill.clone(), value);
    }
    for skill in rated.keys() {
        if !skills.iter().any(|name| name == skill) {
            result.issue(format!("{skill} is not a skill in this game."));
        }
    }
    result.sheet.insert("skills".into(), map_i64(out.clone()));
    result.budget(
        "Skill points",
        out.values().sum::<i64>() as f64,
        as_int(rules.get("skill_points"), 10) as f64,
        "skills",
    );
    let talents = text_list(&result.sheet, "talents");
    if talents.len() != 1 {
        result.issue("Choose one talent.");
    } else if let Some(row) = &arch {
        if !row.2.iter().any(|name| name == &talents[0]) {
            result.issue(format!(
                "{} is not a {} talent.",
                talents[0],
                sheet_str(&result.sheet, "archetype")
            ));
        }
    }
    result
        .sheet
        .insert("talents".into(), strings_json(&talents));
    if let Some(key) = key_attr {
        result.sheet.insert("key_attribute".into(), json!(key));
    }
    let health = values
        .get("Strength")
        .copied()
        .or_else(|| attrs.first().and_then(|name| values.get(name).copied()))
        .unwrap_or(2);
    result.sheet.insert("hp".into(), json!(health));
    result.sheet.insert("max_hp".into(), json!(health));
    let gear = text_list(&result.sheet, "gear");
    result.sheet.insert("gear".into(), strings_json(&gear));
    result
}

fn pool_archetypes(
    rules: &Map<String, Value>,
    attrs: &[String],
    skills: &[String],
) -> BTreeMap<String, (String, Vec<String>, Vec<String>)> {
    if let Some(Value::Object(own)) = rules.get("archetypes") {
        if !own.is_empty() {
            let mut out = BTreeMap::new();
            for (name, spec) in own {
                let Some(spec) = spec.as_object() else {
                    continue;
                };
                out.insert(
                    name.clone(),
                    (
                        spec.get("attribute")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        string_list(spec.get("skills")),
                        string_list(spec.get("talents")),
                    ),
                );
            }
            return out;
        }
    }
    let insight = catalogues::creation_text("insight");
    let shipped = [
        (
            "Soldier",
            "Strength",
            vec!["Endure", "Fight", "Shoot"],
            vec!["Bodyguard", "Hard Hitter", "Sharpshooter"],
        ),
        (
            "Brute",
            "Strength",
            vec!["Endure", "Force", "Fight"],
            vec!["Unbreakable", "Rampage", "Iron Grip"],
        ),
        (
            "Scout",
            "Agility",
            vec!["Move", "Scout", "Survive"],
            vec!["Pathfinder", "Fast Footwork", "Eagle Eye"],
        ),
        (
            "Rogue",
            "Agility",
            vec!["Sneak", "Move", "Manipulate"],
            vec!["Light Fingers", "Backstab", "Shadow"],
        ),
        (
            "Scholar",
            "Wits",
            vec!["Comprehend", insight, "Scout"],
            vec!["Lore Keeper", "Analyst", "Polyglot"],
        ),
        (
            "Tinker",
            "Wits",
            vec!["Comprehend", "Force", "Survive"],
            vec!["Jury-Rigger", "Scrounger", "Inventor"],
        ),
        (
            "Medic",
            "Empathy",
            vec!["Heal", insight, "Endure"],
            vec!["Field Surgeon", "Calm Voice", "Herbalist"],
        ),
        (
            "Leader",
            "Empathy",
            vec!["Manipulate", insight, "Fight"],
            vec!["Commanding", "Inspiring", "Negotiator"],
        ),
    ];
    let mut out = BTreeMap::new();
    for (name, attr, key_skills, talents) in shipped {
        if attrs.iter().any(|row| row == attr)
            && key_skills
                .iter()
                .all(|skill| skills.iter().any(|row| row == skill))
        {
            out.insert(
                name.to_string(),
                (
                    attr.to_string(),
                    key_skills.into_iter().map(str::to_string).collect(),
                    talents.into_iter().map(str::to_string).collect(),
                ),
            );
        }
    }
    out
}

fn check_fate(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "character");
    let rules = creation_rules(profile);
    let lattice = catalogues::creation_is_lattice(profile);
    let fate_skills = [
        "Athletics",
        "Burglary",
        "Contacts",
        "Crafts",
        "Deceive",
        "Drive",
        "Empathy",
        "Fight",
        "Investigate",
        "Lore",
        "Notice",
        "Physique",
        "Provoke",
        "Rapport",
        "Resources",
        "Shoot",
        "Stealth",
        "Will",
    ];
    let skills = {
        let named = string_list(rules.get("skills"));
        if !named.is_empty() {
            named
        } else if lattice {
            fate_skills
                .iter()
                .map(|name| {
                    if *name == "Crafts" {
                        "Craft".into()
                    } else {
                        (*name).to_string()
                    }
                })
                .collect()
        } else {
            fate_skills.iter().map(|name| (*name).to_string()).collect()
        }
    };
    let (aspect_label, stunt_label) = if lattice {
        ("Binding", "Hook")
    } else {
        ("Aspect", "Stunt")
    };
    let aspects = fate_aspects(result.sheet.get("aspects"));
    if aspects.len() != 5 {
        result.issue(format!(
            "Write five {}s: High Concept, Trouble and three more ({} written).",
            aspect_label.to_lowercase(),
            aspects.len()
        ));
    }
    let fixed = ["High Concept", "Trouble"];
    let stored: Vec<Value> = aspects
        .iter()
        .enumerate()
        .map(|(n, (label, text))| {
            let key = if n < 2 {
                fixed[n].to_string()
            } else if !label.is_empty() && !fixed.contains(&label.as_str()) {
                label.clone()
            } else {
                aspect_label.to_string()
            };
            json!({ key: text })
        })
        .collect();
    result.sheet.insert("aspects".into(), json!(stored));
    let rated: BTreeMap<_, _> = ratings(&result.sheet, "skills")
        .into_iter()
        .filter(|(_, value)| *value != 0)
        .collect();
    for (name, value) in &rated {
        if !skills.iter().any(|row| row == name) {
            result.issue(format!("{name} is not a skill in this game."));
        }
        if !(1..=4).contains(value) {
            result.issue(format!(
                "{name} starts between Average (+1) and Great (+4)."
            ));
        }
    }
    let pyramid = fate_pyramid(rules.get("pyramid"));
    let ladder = [(4, "Great"), (3, "Good"), (2, "Fair"), (1, "Average")];
    let mut ratings_desc: Vec<_> = pyramid.iter().collect();
    ratings_desc.sort_by(|a, b| b.0.cmp(a.0));
    for (rating, want) in ratings_desc {
        let have = rated.values().filter(|value| *value == rating).count() as i64;
        if have != *want {
            let name = ladder
                .iter()
                .find(|row| row.0 == *rating)
                .map(|row| row.1.to_string())
                .unwrap_or_else(|| rating.to_string());
            result.issue(format!(
                "The pyramid needs {want} skill{} at {name} (+{rating}); you have {have}.",
                if *want > 1 { "s" } else { "" }
            ));
        }
    }
    let mut ordered: Vec<_> = rated.iter().collect();
    ordered.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let mut skill_map = Map::new();
    for (name, value) in ordered {
        skill_map.insert(name.clone(), json!(value));
    }
    result
        .sheet
        .insert("skills".into(), Value::Object(skill_map));
    let stunts = text_list(&result.sheet, "stunts");
    let free = as_int(rules.get("free_stunts"), 3);
    let profile_refresh = profile_rules(profile);
    let base_refresh = as_int(
        rules
            .get("refresh")
            .or_else(|| profile_refresh.get("refresh")),
        3,
    );
    let refresh = base_refresh - (stunts.len() as i64 - free).max(0);
    if (stunts.len() as i64) < free {
        result.issue(format!(
            "Write {free} {}s ({} written).",
            stunt_label.to_lowercase(),
            stunts.len()
        ));
    }
    if refresh < 1 {
        result.issue("Refresh cannot drop below 1; drop a stunt.");
    }
    result.sheet.insert("stunts".into(), strings_json(&stunts));
    result.sheet.insert("refresh".into(), json!(refresh.max(1)));
    result.sheet.insert(
        catalogues::creation_points_key().to_string(),
        json!(refresh.max(1)),
    );
    let boxes = |skill: &str| {
        let value = rated.get(skill).copied().unwrap_or(0);
        if value >= 3 {
            json!([1, 2, 3, 4])
        } else if value >= 1 {
            json!([1, 2, 3])
        } else {
            json!([1, 2])
        }
    };
    result
        .sheet
        .insert("physical_stress".into(), boxes("Physique"));
    result.sheet.insert("mental_stress".into(), boxes("Will"));
    let mut consequences = json!({"Mild": "", "Moderate": "", "Severe": ""});
    if rated.get("Physique").copied().unwrap_or(0) >= 5 {
        consequences["Mild (physical)"] = json!("");
    }
    if rated.get("Will").copied().unwrap_or(0) >= 5 {
        consequences["Mild (mental)"] = json!("");
    }
    result.sheet.insert("consequences".into(), consequences);
    let hp = result
        .sheet
        .get("physical_stress")
        .and_then(Value::as_array)
        .map(|rows| rows.len() as i64)
        .unwrap_or(2);
    result.sheet.insert("hp".into(), json!(hp));
    result.sheet.insert("max_hp".into(), json!(hp));
    result
}

fn fate_aspects(raw: Option<&Value>) -> Vec<(String, String)> {
    let mut out = vec![];
    let Some(Value::Array(rows)) = raw else {
        return out;
    };
    for item in rows {
        let (label, text) = match item {
            Value::Object(map) if !map.is_empty() => {
                let (label, text) = map.iter().next().unwrap();
                (label.clone(), text.as_str().unwrap_or("").to_string())
            }
            other => (String::new(), other.as_str().unwrap_or("").to_string()),
        };
        let text = text.trim().to_string();
        if !text.is_empty() {
            out.push((label, text));
        }
    }
    out
}

fn fate_pyramid(raw: Option<&Value>) -> BTreeMap<i64, i64> {
    if let Some(Value::Object(map)) = raw {
        return map
            .iter()
            .map(|(key, value)| (key.parse().unwrap_or(0), as_int(Some(value), 0)))
            .collect();
    }
    [(4, 1), (3, 2), (2, 3), (1, 4)].into_iter().collect()
}

fn check_ore(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "character");
    let stats_names = {
        let named = string_list(profile.get("attributes"));
        if named.is_empty() {
            vec![
                "Body".into(),
                "Coordination".into(),
                "Sense".into(),
                "Knowledge".into(),
                "Command".into(),
                "Charm".into(),
            ]
        } else {
            named
        }
    };
    let skills = ore_skills();
    let rated = ratings(&result.sheet, "stats");
    let mut stats = BTreeMap::new();
    for name in &stats_names {
        let value = rated.get(name).copied().unwrap_or(1);
        if !(1..=5).contains(&value) {
            result.issue(format!("{name} must be 1d–5d."));
        }
        stats.insert(name.clone(), value);
    }
    let dice = ratings(&result.sheet, "skill_dice");
    let mut under = HashMap::new();
    for stat in &stats_names {
        if let Some(list) = skills.get(stat.as_str()) {
            for skill in *list {
                under.insert(*skill, stat.clone());
            }
        }
    }
    let mut pools = BTreeMap::new();
    for (name, value) in &dice {
        if *value == 0 {
            continue;
        }
        let Some(stat) = under.get(name.as_str()) else {
            result.issue(format!("{name} is not a skill under any stat."));
            continue;
        };
        if !(0..=5).contains(value) {
            result.issue(format!("{name} must be 0–5 dice."));
        }
        let pool = stats.get(stat).copied().unwrap_or(1) + value;
        if pool > 10 {
            result.issue(format!(
                "{name} makes a {pool}-die pool; no pool goes above 10."
            ));
        }
        pools.insert(name.clone(), pool.min(10));
    }
    let specials = text_list(&result.sheet, "special_dice");
    let advantages = text_list(&result.sheet, "advantages");
    let spent = stats.values().map(|value| value - 1).sum::<i64>() * 5
        + dice.values().sum::<i64>()
        + specials.iter().map(|line| trailing_cost(line)).sum::<i64>()
        + advantages
            .iter()
            .map(|line| trailing_cost(line))
            .sum::<i64>();
    for line in &specials {
        let low = line.to_lowercase();
        if !(low.starts_with("expert die") || low.starts_with("master die")) {
            result.issue(format!(
                "“{line}” should read Expert Die: Skill (1) or Master Die: Skill (5)."
            ));
        } else if low.starts_with("master die") && trailing_cost(line) != 5 {
            result.issue("A Master Die costs 5 points.");
        } else if low.starts_with("expert die") && trailing_cost(line) != 1 {
            result.issue("An Expert Die costs 1 point.");
        }
    }
    result.budget(
        "Build points",
        spent as f64,
        as_int(creation_rules(profile).get("points"), 75) as f64,
        "stats",
    );
    result.sheet.insert("stats".into(), map_i64(stats));
    result.sheet.insert(
        "skill_dice".into(),
        map_i64(dice.into_iter().filter(|(_, value)| *value != 0).collect()),
    );
    result.sheet.insert("skills".into(), map_i64(pools));
    result
        .sheet
        .insert("special_dice".into(), strings_json(&specials));
    result
        .sheet
        .insert("advantages".into(), strings_json(&advantages));
    let locations = [
        ("Head (10)", 4),
        ("Torso (7–9)", 10),
        ("Right arm (5–6)", 5),
        ("Left arm (3–4)", 5),
        ("Right leg (2)", 5),
        ("Left leg (1)", 5),
    ];
    let mut loc = Map::new();
    let mut hp = 0;
    for (name, boxes) in locations {
        loc.insert(
            name.into(),
            json!({"boxes": boxes, "shock": 0, "killing": 0}),
        );
        hp += boxes;
    }
    result.sheet.insert("locations".into(), Value::Object(loc));
    result.sheet.insert("hp".into(), json!(hp));
    result.sheet.insert("max_hp".into(), json!(hp));
    let gear = text_list(&result.sheet, "gear");
    result.sheet.insert("gear".into(), strings_json(&gear));
    result
}

fn ore_skills() -> HashMap<&'static str, &'static [&'static str]> {
    HashMap::from([
        (
            "Body",
            &["Athletics", "Endurance", "Fight", "Parry", "Run", "Vigor"][..],
        ),
        (
            "Coordination",
            &[
                "Climb",
                "Dodge",
                "Ride",
                "Stealth",
                "Weapon (Sword)",
                "Weapon (Bow)",
                "Weapon (Spear)",
            ][..],
        ),
        (
            "Sense",
            &[
                "Direction",
                "Eerie",
                "Empathy",
                "Hearing",
                "Scrutinize",
                "Sight",
                "Taste/Touch/Smell",
            ][..],
        ),
        (
            "Knowledge",
            &[
                "Healing",
                "Language (Native)",
                "Lore",
                "Strategy",
                "Tactics",
                "Student (Law)",
            ][..],
        ),
        ("Command", &["Haggle", "Inspire", "Intimidate"][..]),
        (
            "Charm",
            &["Fascinate", "Graces", "Jest", "Lie", "Plead"][..],
        ),
    ])
}

fn trailing_cost(line: &str) -> i64 {
    costed_paren(line).map(|(_, cost)| cost).unwrap_or(0)
}

fn check_icrpg(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "hero");
    let stats = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
    let efforts = [
        ("Basic", 4),
        ("Weapons", 6),
        ("Guns", 8),
        ("Magic", 10),
        ("Ultimate", 12),
    ];
    let life_forms = [
        ("Human", vec![("INT", 1), ("CHA", 1)]),
        ("Dwarf", vec![("STR", 1), ("CON", 1)]),
        ("Elf", vec![("DEX", 1), ("CHA", 1)]),
        ("Torton", vec![("CON", 1), ("Magic", 1)]),
        ("Gerblin", vec![("DEX", 1), ("Guns", 1)]),
    ];
    let types = [
        (
            "Warrior",
            ["Slayer", "Defender", "Pit Fighter"],
            ["Weapon Gem", "Shield Glove", "Battle Standard"],
        ),
        (
            "Hunter",
            ["Quick Draw", "Dead Eye", "Trap Expert"],
            ["Crystal Scope", "Arcane Cartridge", "Trap Launcher"],
        ),
        (
            "Shadow",
            ["Assassin", "Thief", "Scout"],
            ["Dagger Kit", "Spider Claws", "Pocket Cloak"],
        ),
        (
            "Bard",
            ["Battle Hymn", "Provoker", "Thespian"],
            ["Fine Instrument", "Heirloom", "Reverse Cloak"],
        ),
        (
            "Mage",
            ["Spell Scholar", "Wild Power", "Dark Pact"],
            ["Astral Grimoire", "Memory Ring", "The Master's Skull"],
        ),
        (
            "Priest",
            ["Elemental", "Healer", "Monk"],
            ["Greenstaff", "Book of Truths", "Amber Beads"],
        ),
    ];
    let loot_table = icrpg_loot();
    let life_names: Vec<&str> = life_forms.iter().map(|row| row.0).collect();
    let type_names: Vec<&str> = types.iter().map(|row| row.0).collect();
    let life = if check_choice(&mut result, "life_form", &life_names, "Life form") {
        life_forms
            .iter()
            .find(|row| row.0 == sheet_str(&result.sheet, "life_form"))
    } else {
        None
    };
    let kind = if check_choice(&mut result, "type", &type_names, "Type") {
        types
            .iter()
            .find(|row| row.0 == sheet_str(&result.sheet, "type"))
    } else {
        None
    };
    if let Some(kind) = kind {
        let ability = sheet_str(&result.sheet, "starting_ability");
        if !kind.1.contains(&ability.as_str()) {
            result.issue(format!(
                "Choose a {} starting ability: {}.",
                sheet_str(&result.sheet, "type"),
                kind.1.join(", ")
            ));
        }
        let loot = sheet_str(&result.sheet, "starting_loot");
        if !kind.2.contains(&loot.as_str()) {
            result.issue(format!(
                "Choose a {} starting loot: {}.",
                sheet_str(&result.sheet, "type"),
                kind.2.join(", ")
            ));
        }
    }
    let points = ratings(&result.sheet, "stat_points");
    let effort_pts = ratings(&result.sheet, "effort_points");
    for name in points.keys() {
        if !stats.contains(&name.as_str()) {
            result.issue(format!("{name} is not a stat."));
        }
    }
    for name in effort_pts.keys() {
        if !efforts.iter().any(|row| row.0 == name) {
            result.issue(format!("{name} is not an Effort."));
        }
    }
    result.budget(
        "Stat points",
        points.values().sum::<i64>() as f64,
        as_int(creation_rules(profile).get("stat_points"), 6) as f64,
        "stat_points",
    );
    result.budget(
        "Effort points",
        effort_pts.values().sum::<i64>() as f64,
        as_int(creation_rules(profile).get("effort_points"), 4) as f64,
        "effort_points",
    );
    let life_bonus = |name: &str| {
        life.and_then(|row| row.1.iter().find(|pair| pair.0 == name).map(|pair| pair.1))
            .unwrap_or(0)
    };
    let mut scored = BTreeMap::new();
    for name in stats {
        let value = points.get(name).copied().unwrap_or(0) + life_bonus(name);
        if value > 10 {
            result.issue(format!("{name} cannot exceed +10."));
        }
        scored.insert(name.to_string(), value);
    }
    let mut bonus = BTreeMap::new();
    for (name, _) in efforts {
        bonus.insert(
            name.to_string(),
            effort_pts.get(name).copied().unwrap_or(0) + life_bonus(name),
        );
    }
    let loot = text_list(&result.sheet, "basic_loot");
    for item in &loot {
        if !loot_table.iter().any(|row| row.0 == item) {
            result.issue(format!("{item} is not Alfheim basic loot."));
        }
    }
    if loot.len() != 4 {
        result.issue(format!("Take 4 basic loot ({} chosen).", loot.len()));
    }
    let armour: i64 = loot
        .iter()
        .map(|item| {
            loot_table
                .iter()
                .find(|row| row.0 == item)
                .map(|row| row.1)
                .unwrap_or(0)
        })
        .sum();
    result.sheet.insert("stat_points".into(), map_i64(points));
    result
        .sheet
        .insert("effort_points".into(), map_i64(effort_pts));
    result
        .sheet
        .insert("basic_loot".into(), strings_json(&loot));
    result.sheet.insert("stats".into(), map_i64(scored.clone()));
    let mut effort_map = Map::new();
    for (name, die) in efforts {
        effort_map.insert(name.into(), json!(die));
    }
    result
        .sheet
        .insert("effort".into(), Value::Object(effort_map));
    result.sheet.insert("effort_bonus".into(), map_i64(bonus));
    result.sheet.insert("hearts".into(), json!(1));
    result.sheet.insert("hp".into(), json!(10));
    result.sheet.insert("max_hp".into(), json!(10));
    let defense = 10 + scored.get("CON").copied().unwrap_or(0) + armour;
    result.sheet.insert("defense".into(), json!(defense));
    result.sheet.insert("ac".into(), json!(defense));
    let mut carried = vec![];
    let starting = sheet_str(&result.sheet, "starting_loot");
    if !starting.is_empty() {
        carried.push(starting);
    }
    carried.extend(loot);
    result.sheet.insert("loot".into(), strings_json(&carried));
    let ability = sheet_str(&result.sheet, "starting_ability");
    result.sheet.insert(
        "features".into(),
        if ability.is_empty() {
            json!([])
        } else {
            json!([format!("Starting ability: {ability}")])
        },
    );
    result
}

fn icrpg_loot() -> &'static [(&'static str, i64)] {
    &[
        ("Adventurer's Pack", 0),
        ("Miner's Pack", 0),
        ("Polar Pack", 0),
        ("Fisherman's Satchel", 0),
        ("Mender's Toolbox", 0),
        ("Healer's Case", 0),
        ("Climbing Gear", 0),
        ("Mixed Armor Garb", 2),
        ("Heavy Plate and Chain Armor", 4),
        ("Common Shield", 2),
        ("Iron Shield", 3),
        ("Traveler's Garb", 1),
        ("Sword and Scabbard", 0),
        ("Battle Axe and Harness", 0),
        ("Spearman's Kit", 0),
        ("Bow and Quiver", 0),
        ("Crossbow and Bolt Kit", 0),
        ("Warhammer", 0),
        ("Great Sword", 0),
        ("Knife Belt", 0),
        ("Knight's Weapon Kit", 0),
        ("Quarter Staff and Wraps", 0),
        ("Exotic Weaponry", 0),
        ("Maps", 0),
    ]
}

fn check_fitd(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "scoundrel");
    let rules = creation_rules(profile);
    let playbooks = fitd_playbooks();
    let heritages = [
        "Akoros",
        "The Dagger Isles",
        "Iruvia",
        "Severos",
        "Skovlan",
        "Tycheros",
    ];
    let backgrounds = [
        "Academic",
        "Labor",
        "Law",
        "Trade",
        "Military",
        "Noble",
        "Underworld",
    ];
    let vices = [
        "Faith",
        "Gambling",
        "Luxury",
        "Obligation",
        "Pleasure",
        "Stupor",
        "Weird",
    ];
    let playbook_names: Vec<&str> = playbooks.iter().map(|row| row.0).collect();
    let playbook = if check_choice(&mut result, "playbook", &playbook_names, "Playbook") {
        playbooks
            .iter()
            .find(|row| row.0 == sheet_str(&result.sheet, "playbook"))
    } else {
        None
    };
    check_choice(&mut result, "heritage", &heritages, "Heritage");
    check_choice(&mut result, "background_choice", &backgrounds, "Background");
    check_choice(&mut result, "vice", &vices, "Vice");
    if sheet_str(&result.sheet, "vice_purveyor").trim().is_empty() {
        result.issue("Name your vice purveyor.");
    }
    let rated = ratings(&result.sheet, "actions");
    let groups = catalogues::creation_fitd_groups();
    let every: Vec<&str> = groups
        .iter()
        .flat_map(|row| row.1.iter().copied())
        .collect();
    for name in rated.keys() {
        if !every.contains(&name.as_str()) {
            result.issue(format!("{name} is not an action."));
        }
    }
    let start = playbook.map(|row| row.1.clone()).unwrap_or_default();
    let mut actions = BTreeMap::new();
    for name in &every {
        let start_value = start
            .iter()
            .find(|row| row.0 == *name)
            .map(|row| row.1)
            .unwrap_or(0);
        actions.insert(
            (*name).to_string(),
            rated.get(*name).copied().unwrap_or(start_value),
        );
    }
    let max_dots = as_int(rules.get("max_dots"), 2);
    for (name, value) in &actions {
        let start_value = start
            .iter()
            .find(|row| row.0 == name)
            .map(|row| row.1)
            .unwrap_or(0);
        if *value < start_value {
            result.issue(format!(
                "{name} cannot drop below the playbook's {start_value}."
            ));
        }
        if *value > max_dots {
            result.issue(format!("{name} may have at most 2 dots at creation."));
        }
    }
    let added = actions.values().sum::<i64>() - start.iter().map(|row| row.1).sum::<i64>();
    result.budget(
        "Action dots",
        added as f64,
        as_int(rules.get("free_dots"), 4) as f64,
        "actions",
    );
    result
        .sheet
        .insert("actions".into(), map_i64(actions.clone()));
    let mut attributes = Map::new();
    for (attr, names) in groups {
        let count = names
            .iter()
            .filter(|name| actions.get(**name).copied().unwrap_or(0) > 0)
            .count() as i64;
        attributes.insert((*attr).to_string(), json!(count));
    }
    result
        .sheet
        .insert("attributes".into(), Value::Object(attributes));
    let special = text_list(&result.sheet, "special_abilities");
    if special.len() != 1 {
        result.issue("Choose one special ability.");
    } else if let Some(playbook) = playbook {
        if !playbook.2.contains(&special[0].as_str()) {
            result.issue(format!(
                "{} is not a {} ability.",
                special[0],
                sheet_str(&result.sheet, "playbook")
            ));
        }
    }
    result
        .sheet
        .insert("special_abilities".into(), strings_json(&special));
    for key in ["friend", "rival"] {
        if sheet_str(&result.sheet, key).trim().is_empty() {
            result.issue(format!(
                "Name your {}.",
                if key == "friend" {
                    "close friend"
                } else {
                    "rival"
                }
            ));
        }
    }
    result.sheet.insert("stress".into(), json!(0));
    result.sheet.insert(
        "max_stress".into(),
        json!(as_int(rules.get("max_stress"), 9)),
    );
    result.sheet.insert("trauma".into(), json!(0));
    result.sheet.insert("max_trauma".into(), json!(4));
    result.sheet.insert("harm".into(), json!([]));
    result.sheet.insert(
        "concept".into(),
        json!(playbook.map(|row| row.3).unwrap_or("")),
    );
    result.sheet.insert("hp".into(), json!(3));
    result.sheet.insert("max_hp".into(), json!(3));
    let gear = text_list(&result.sheet, "gear");
    result.sheet.insert("gear".into(), strings_json(&gear));
    result
}

fn fitd_playbooks() -> Vec<FitdPlaybook> {
    vec![
        (
            "Cutter",
            vec![("Skirmish", 2), ("Command", 1)],
            &[
                "Battleborn",
                "Bodyguard",
                "Ghost Fighter",
                "Leader",
                "Mule",
                "Not to Be Trifled With",
                "Savage",
                "Vigorous",
            ],
            "A dangerous and intimidating fighter",
        ),
        (
            "Hound",
            vec![("Hunt", 2), ("Survey", 1)],
            &[
                "Sharpshooter",
                "Focused",
                "Ghost Hunter",
                "Scout",
                "Survivor",
                "Tough as Nails",
                "Vengeful",
            ],
            "A deadly sharpshooter and tracker",
        ),
        (
            "Leech",
            vec![("Tinker", 2), ("Wreck", 1)],
            &[
                "Alchemist",
                "Analyst",
                "Artificer",
                "Fortitude",
                "Ghost Ward",
                "Physicker",
                "Saboteur",
                "Venomous",
            ],
            "A saboteur and technician",
        ),
        (
            "Lurk",
            vec![("Prowl", 2), (catalogues::creation_text("finesse"), 1)],
            &[
                "Infiltrator",
                "Ambush",
                "Daredevil",
                "The Devil's Footsteps",
                "Expertise",
                "Ghost Veil",
                "Reflexes",
                "Shadow",
            ],
            "A stealthy infiltrator and burglar",
        ),
        (
            "Slide",
            vec![("Sway", 2), ("Consort", 1)],
            &[
                "Rook's Gambit",
                "Cloak & Dagger",
                "Ghost Voice",
                "Like Looking into a Mirror",
                "A Little Something on the Side",
                "Mesmerism",
                "Subterfuge",
                "Trust in Me",
            ],
            "A subtle manipulator and spy",
        ),
        (
            "Spider",
            vec![("Consort", 2), ("Study", 1)],
            &[
                "Foresight",
                "Calculating",
                "Connected",
                "Functioning Vice",
                "Ghost Contract",
                "Jail Bird",
                "Mastermind",
                "Weaving the Web",
            ],
            "A devious mastermind",
        ),
        (
            "Whisper",
            vec![("Attune", 2), ("Study", 1)],
            &[
                "Compel",
                "Ghost Mind",
                "Iron Will",
                "Occultist",
                "Ritual",
                "Strange Methods",
                "Tempest",
                "Warded",
            ],
            "An arcane adept and channeler",
        ),
    ]
}

fn osr_mod(score: i64) -> i64 {
    if score <= 3 {
        -3
    } else if score <= 5 {
        -2
    } else if score <= 8 {
        -1
    } else if score <= 12 {
        0
    } else if score <= 15 {
        1
    } else if score <= 17 {
        2
    } else {
        3
    }
}

fn check_osr(_profile: &Value, draft: &Value, roll: Option<&str>, rng: &mut Rng) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "adventurer");
    let abilities = ["STR", "INT", "WIS", "DEX", "CON", "CHA"];
    if roll == Some("rolled") {
        let mut rolled = Map::new();
        for name in abilities {
            rolled.insert(
                name.into(),
                json!((0..3).map(|_| rng.randint(1, 6)).sum::<i64>()),
            );
        }
        result
            .sheet
            .insert("rolled".into(), Value::Object(rolled.clone()));
        result.sheet.insert("scores".into(), Value::Object(rolled));
    }
    let classes = osr_classes();
    let class_names: Vec<&str> = classes.iter().map(|row| row.0).collect();
    let mut cls_name = sheet_str(&result.sheet, "class");
    let mut cls = if check_choice(&mut result, "class", &class_names, "Class") {
        classes.iter().find(|row| row.0 == cls_name)
    } else {
        None
    };
    if cls.is_none() {
        cls_name = "Fighter".into();
        cls = classes.iter().find(|row| row.0 == "Fighter");
    }
    let cls = cls.unwrap();
    if roll == Some("hp") {
        result
            .sheet
            .insert("hp_roll".into(), json!(rng.randint(1, cls.1)));
    }
    let rolled = ratings(&result.sheet, "rolled");
    if abilities
        .iter()
        .filter(|name| rolled.contains_key(**name))
        .count()
        != 6
    {
        result.issue("Roll 3d6 in order for all six abilities.");
    }
    let mut scores = ratings(&result.sheet, "scores");
    if scores.is_empty() {
        scores = rolled.clone();
    }
    let mut raised = 0;
    let mut lowered = 0;
    for name in abilities {
        let rolled_value = rolled.get(name).copied().unwrap_or(10);
        let score = *scores.entry(name.to_string()).or_insert(rolled_value);
        if !(3..=18).contains(&rolled_value) {
            result.issue(format!("Rolled {name} must be 3–18."));
        }
        if score > rolled_value {
            if !cls.2.contains(&name) {
                result.issue(format!(
                    "Only a prime requisite ({}) may be raised.",
                    cls.2.join(", ")
                ));
            }
            raised += score - rolled_value;
        } else if score < rolled_value {
            if !["STR", "INT", "WIS"].contains(&name) || cls.2.contains(&name) {
                result.issue(format!("{name} cannot be lowered."));
            }
            if score < 9 {
                result.issue(format!("{name} cannot be lowered below 9."));
            }
            lowered += rolled_value - score;
        }
    }
    if lowered != 0 && lowered != raised * 2 {
        result.issue(format!(
            "Lowering {lowered} points buys {} in the prime requisite (you raised {raised}).",
            lowered / 2
        ));
    }
    if raised != 0 && lowered < raised * 2 {
        result.issue("Each point of prime requisite costs two points lowered.");
    }
    for (name, need) in cls.3 {
        if scores.get(*name).copied().unwrap_or(0) < *need {
            result.issue(format!(
                "A {} needs {name} {need}.",
                cls_name.to_lowercase()
            ));
        }
    }
    let mut rolled_out = BTreeMap::new();
    let mut scores_out = BTreeMap::new();
    for name in abilities {
        rolled_out.insert(name.to_string(), rolled.get(name).copied().unwrap_or(10));
        scores_out.insert(name.to_string(), scores.get(name).copied().unwrap_or(10));
    }
    result.sheet.insert("rolled".into(), map_i64(rolled_out));
    result
        .sheet
        .insert("scores".into(), map_i64(scores_out.clone()));
    let mut mods = BTreeMap::new();
    for name in abilities {
        mods.insert(
            name.to_string(),
            osr_mod(scores_out.get(name).copied().unwrap_or(10)),
        );
    }
    result
        .sheet
        .insert("abilities".into(), map_i64(mods.clone()));
    check_choice(
        &mut result,
        "alignment",
        &["Lawful", "Neutral", "Chaotic"],
        "Alignment",
    );
    let mut hp_roll = as_int(result.sheet.get("hp_roll"), 0);
    if !(1..=cls.1).contains(&hp_roll) {
        result.issue(format!("Roll the d{} hit die.", cls.1));
        hp_roll = hp_roll.clamp(1, cls.1);
    }
    result.sheet.insert("hp_roll".into(), json!(hp_roll));
    let hp = (hp_roll + mods.get("CON").copied().unwrap_or(0)).max(1);
    result.sheet.insert("hp".into(), json!(hp));
    result.sheet.insert("max_hp".into(), json!(hp));
    let armour_table = [
        ("None", 9),
        ("Leather", 7),
        ("Chain mail", 5),
        ("Plate mail", 3),
    ];
    let mut armour = sheet_str(&result.sheet, "armour");
    if armour.is_empty() {
        armour = "None".into();
    }
    let shield = sheet_str(&result.sheet, "shield") == "Yes";
    if !armour_table.iter().any(|row| row.0 == armour) {
        result.issue(format!("{armour} is not armour in these rules."));
        armour = "None".into();
    }
    if cls_name == "Magic-User" && (armour != "None" || shield) {
        result.issue("Magic-users wear no armour and carry no shield.");
    }
    if cls_name == "Thief" && (!["None", "Leather"].contains(&armour.as_str()) || shield) {
        result.issue("Thieves wear leather armour at most, with no shield.");
    }
    let weapons = osr_weapons();
    let mut weapon = sheet_str(&result.sheet, "weapon");
    if !weapons.iter().any(|row| row.0 == weapon) {
        result.issue("Choose a weapon.");
        weapon = "Dagger".into();
    }
    if cls_name == "Cleric" && !["Mace", "War hammer", "Staff", "Sling"].contains(&weapon.as_str())
    {
        result.issue("Clerics use only blunt weapons.");
    }
    if cls_name == "Magic-User" && weapon != "Dagger" {
        result.issue("Magic-users may use only a dagger.");
    }
    if (cls_name == "Halfling" || cls_name == "Dwarf")
        && ["Two-handed sword", "Long bow"].contains(&weapon.as_str())
    {
        result.issue(format!(
            "{} cannot use two-handed swords or long bows.",
            if cls_name == "Halfling" {
                "Halflings"
            } else {
                "Dwarves"
            }
        ));
    }
    let armour_ac = armour_table
        .iter()
        .find(|row| row.0 == armour)
        .map(|row| row.1)
        .unwrap_or(9);
    result.sheet.insert(
        "ac".into(),
        json!(armour_ac - i64::from(shield) - mods.get("DEX").copied().unwrap_or(0)),
    );
    result.sheet.insert("thac0".into(), json!(19));
    let ranged = ["Short bow", "Long bow", "Crossbow", "Sling"].contains(&weapon.as_str());
    let to_hit = if ranged {
        mods.get("DEX").copied().unwrap_or(0) + i64::from(cls_name == "Halfling")
    } else {
        mods.get("STR").copied().unwrap_or(0)
    };
    result.sheet.insert("to_hit".into(), json!(to_hit));
    let die = weapons
        .iter()
        .find(|row| row.0 == weapon)
        .map(|row| row.1)
        .unwrap_or("1d4");
    let str_mod = mods.get("STR").copied().unwrap_or(0);
    let damage = if ranged || str_mod == 0 {
        die.to_string()
    } else {
        format!("{die}{str_mod:+}")
    };
    result.sheet.insert("damage".into(), json!(damage.clone()));
    result.sheet.insert(
        "weapons".into(),
        json!([{"name": weapon, "damage": damage, "attack": format!("THAC0 19, {to_hit:+}")}]),
    );
    let saves = ["Death", "Wands", "Paralysis", "Breath", "Spells"];
    let mut stats = Map::new();
    for (name, value) in saves.iter().zip(cls.4.iter()) {
        let adj = if *name == "Wands" || *name == "Spells" {
            mods.get("WIS").copied().unwrap_or(0)
        } else {
            0
        };
        stats.insert((*name).to_string(), json!(value - adj));
    }
    result
        .sheet
        .insert("stats".into(), Value::Object(stats.clone()));
    result.sheet.insert("saves".into(), Value::Object(stats));
    let mut skills = Map::new();
    skills.insert("Attack".into(), json!(to_hit));
    if cls_name == "Thief" {
        let thief = json!({
            "Climb Sheer Surfaces": 87,
            "Find/Remove Traps": 10,
            "Hide in Shadows": 10,
            "Move Silently": 20,
            "Open Locks": 15,
            "Pick Pockets": 20,
            "Hear Noise (in 6)": 2
        });
        result.sheet.insert("thief_skills".into(), thief.clone());
        if let Some(map) = thief.as_object() {
            for (key, value) in map {
                if key != "Hear Noise (in 6)" {
                    skills.insert(key.clone(), value.clone());
                }
            }
        }
    }
    result.sheet.insert("skills".into(), Value::Object(skills));
    let spells = text_list(&result.sheet, "spells");
    if ["Magic-User", "Elf"].contains(&cls_name.as_str()) && spells.len() != 1 {
        result.issue("A starting spellbook holds one 1st-level spell.");
    }
    if !["Magic-User", "Elf"].contains(&cls_name.as_str()) && !spells.is_empty() {
        result.issue("Only magic-users and elves start with a spell.");
    }
    result.sheet.insert("spells".into(), strings_json(&spells));
    let mut languages = text_list(&result.sheet, "languages");
    if languages.is_empty() {
        let alignment = sheet_str(&result.sheet, "alignment");
        languages = vec![
            "Common".into(),
            format!(
                "{} alignment tongue",
                if alignment.is_empty() {
                    "Neutral"
                } else {
                    alignment.as_str()
                }
            ),
        ];
    }
    let extra = mods.get("INT").copied().unwrap_or(0).max(0);
    let racial = if ["Dwarf", "Elf", "Halfling"].contains(&cls_name.as_str()) {
        4
    } else {
        0
    };
    if languages.len() as i64 > 2 + extra + racial {
        result.issue(format!(
            "INT {} allows {extra} extra language{}.",
            scores_out.get("INT").copied().unwrap_or(10),
            if extra != 1 { "s" } else { "" }
        ));
    }
    result
        .sheet
        .insert("languages".into(), strings_json(&languages));
    result.sheet.insert("features".into(), json!(cls.5));
    result.sheet.insert("level".into(), json!(1));
    let gear = text_list(&result.sheet, "gear");
    result.sheet.insert("gear".into(), strings_json(&gear));
    result
}

fn osr_classes() -> Vec<OsrClass> {
    vec![
        (
            "Cleric",
            6,
            &["WIS"],
            &[],
            [11, 12, 14, 16, 15],
            &["Turn undead", "Spells from 2nd level", "No edged weapons"],
        ),
        (
            "Fighter",
            8,
            &["STR"],
            &[],
            [12, 13, 14, 15, 16],
            &["Any armour and weapon"],
        ),
        (
            "Magic-User",
            4,
            &["INT"],
            &[],
            [13, 14, 13, 16, 15],
            &["Spellbook: one 1st-level spell", "No armour", "Dagger only"],
        ),
        (
            "Thief",
            4,
            &["DEX"],
            &[],
            [13, 14, 13, 16, 15],
            &[
                "Thief skills",
                "Backstab (+4, ×2 damage)",
                "Leather armour only",
            ],
        ),
        (
            "Dwarf",
            8,
            &["STR"],
            &[("CON", 9)],
            [8, 9, 10, 13, 12],
            &[
                "Infravision 60'",
                "Detect construction tricks",
                "Listen at doors 2-in-6",
            ],
        ),
        (
            "Elf",
            6,
            &["INT", "STR"],
            &[("INT", 9)],
            [12, 13, 13, 15, 15],
            &[
                "Infravision 60'",
                "Detect secret doors 2-in-6",
                "Immune to ghoul paralysis",
                "Spellbook: one 1st-level spell",
            ],
        ),
        (
            "Halfling",
            6,
            &["DEX", "STR"],
            &[("DEX", 9), ("CON", 9)],
            [8, 9, 10, 13, 12],
            &["Hide 90% outdoors", "+1 missiles", "−2 AC vs large foes"],
        ),
    ]
}

fn osr_weapons() -> &'static [(&'static str, &'static str)] {
    &[
        ("Dagger", "1d4"),
        ("Short sword", "1d6"),
        ("Sword", "1d8"),
        ("Two-handed sword", "1d10"),
        ("Mace", "1d6"),
        ("War hammer", "1d6"),
        ("Hand axe", "1d6"),
        ("Battle axe", "1d8"),
        ("Spear", "1d6"),
        ("Staff", "1d4"),
        ("Short bow", "1d6"),
        ("Long bow", "1d6"),
        ("Crossbow", "1d6"),
        ("Sling", "1d4"),
    ]
}

fn percentile_chars() -> [&'static str; 8] {
    ["STR", "CON", "SIZ", "DEX", "APP", "INT", "POW", "EDU"]
}

fn percentile_two_d6(name: &str) -> bool {
    matches!(name, "SIZ" | "INT" | "EDU")
}

fn percentile_skills() -> &'static [(&'static str, PercentileBase)] {
    &[
        ("Accounting", PercentileBase::Fixed(5)),
        ("Anthropology", PercentileBase::Fixed(1)),
        ("Appraise", PercentileBase::Fixed(5)),
        ("Archaeology", PercentileBase::Fixed(1)),
        ("Art/Craft (Photography)", PercentileBase::Fixed(5)),
        ("Art/Craft (Acting)", PercentileBase::Fixed(5)),
        ("Art/Craft (Literature)", PercentileBase::Fixed(5)),
        ("Charm", PercentileBase::Fixed(15)),
        ("Climb", PercentileBase::Fixed(20)),
        ("Credit Rating", PercentileBase::Fixed(0)),
        ("Cthulhu Mythos", PercentileBase::Fixed(0)),
        ("Disguise", PercentileBase::Fixed(5)),
        ("Dodge", PercentileBase::HalfDex),
        ("Drive Auto", PercentileBase::Fixed(20)),
        ("Electrical Repair", PercentileBase::Fixed(10)),
        ("Fast Talk", PercentileBase::Fixed(5)),
        ("Fighting (Brawl)", PercentileBase::Fixed(25)),
        ("Firearms (Handgun)", PercentileBase::Fixed(20)),
        ("Firearms (Rifle/Shotgun)", PercentileBase::Fixed(25)),
        ("First Aid", PercentileBase::Fixed(30)),
        ("History", PercentileBase::Fixed(5)),
        ("Intimidate", PercentileBase::Fixed(15)),
        ("Jump", PercentileBase::Fixed(20)),
        ("Language (Latin)", PercentileBase::Fixed(1)),
        ("Language (Own)", PercentileBase::Edu),
        ("Law", PercentileBase::Fixed(5)),
        ("Library Use", PercentileBase::Fixed(20)),
        ("Listen", PercentileBase::Fixed(20)),
        ("Locksmith", PercentileBase::Fixed(1)),
        ("Mechanical Repair", PercentileBase::Fixed(10)),
        ("Medicine", PercentileBase::Fixed(1)),
        ("Natural World", PercentileBase::Fixed(10)),
        ("Navigate", PercentileBase::Fixed(10)),
        ("Occult", PercentileBase::Fixed(5)),
        ("Operate Heavy Machinery", PercentileBase::Fixed(1)),
        ("Persuade", PercentileBase::Fixed(10)),
        ("Pilot (Aircraft)", PercentileBase::Fixed(1)),
        ("Psychoanalysis", PercentileBase::Fixed(1)),
        ("Psychology", PercentileBase::Fixed(10)),
        ("Ride", PercentileBase::Fixed(5)),
        ("Science (Biology)", PercentileBase::Fixed(1)),
        ("Science (Chemistry)", PercentileBase::Fixed(1)),
        ("Science (Pharmacy)", PercentileBase::Fixed(1)),
        ("Sleight of Hand", PercentileBase::Fixed(10)),
        ("Spot Hidden", PercentileBase::Fixed(25)),
        ("Stealth", PercentileBase::Fixed(20)),
        ("Survival", PercentileBase::Fixed(10)),
        ("Swim", PercentileBase::Fixed(20)),
        ("Throw", PercentileBase::Fixed(20)),
        ("Track", PercentileBase::Fixed(10)),
    ]
}

#[derive(Clone, Copy)]
enum PercentileBase {
    Fixed(i64),
    HalfDex,
    Edu,
}

fn percentile_base(skill: &str, chars: &BTreeMap<String, i64>) -> Option<i64> {
    if let Some((_, base)) = percentile_skills().iter().find(|row| row.0 == skill) {
        return Some(match base {
            PercentileBase::Fixed(value) => *value,
            PercentileBase::HalfDex => chars.get("DEX").copied().unwrap_or(0) / 2,
            PercentileBase::Edu => chars.get("EDU").copied().unwrap_or(0),
        });
    }
    if skill.contains('(') && skill.ends_with(')') {
        let (head, spec) = skill[..skill.len() - 1].split_once('(')?;
        let head = head.trim();
        let spec = spec.trim();
        return match head {
            "Art/Craft" if !spec.is_empty() => Some(5),
            "Science" if !spec.is_empty() => Some(1),
            "Language" if !spec.is_empty() => Some(1),
            "Pilot" if !spec.is_empty() => Some(1),
            "Survival" if !spec.is_empty() => Some(10),
            "Fighting" => Some(match spec {
                "Brawl" => 25,
                "Axe" => 15,
                "Flail" => 10,
                "Garrote" => 15,
                "Spear" => 20,
                "Sword" => 20,
                "Whip" => 5,
                "Chainsaw" => 10,
                _ => return None,
            }),
            "Firearms" => Some(match spec {
                "Handgun" => 20,
                "Rifle/Shotgun" => 25,
                "Bow" => 15,
                "Heavy Weapons" => 10,
                "Machine Gun" => 10,
                "Submachine Gun" => 15,
                _ => return None,
            }),
            _ => None,
        };
    }
    None
}

fn percentile_brp(profile: &Value) -> bool {
    catalogues::creation_is_brp(profile)
}

fn percentile_occupations(profile: &Value) -> Vec<PercentileOccupation> {
    let rules = creation_rules(profile);
    if let Some(Value::Object(own)) = rules.get("occupations") {
        if !own.is_empty() {
            return own
                .iter()
                .filter_map(|(name, spec)| {
                    let spec = spec.as_object()?;
                    let credit = spec
                        .get("credit")
                        .and_then(Value::as_array)
                        .map(|rows| (as_int(rows.first(), 9), as_int(rows.get(1), 30)))
                        .unwrap_or((9, 30));
                    Some((
                        name.clone(),
                        spec.get("points")
                            .and_then(Value::as_str)
                            .unwrap_or("EDU*4")
                            .to_string(),
                        credit,
                        string_list(spec.get("skills")),
                    ))
                })
                .collect();
        }
    }
    let rows: &[PercentileOccupationRow] = if percentile_brp(profile) {
        &[
            (
                "Scholar",
                "EDU*4",
                (10, 40),
                &[
                    "History",
                    "Library Use",
                    "Language",
                    "Language (Own)",
                    "Natural World|Occult",
                    "Science",
                    "Psychology",
                    "any",
                ],
            ),
            (
                "Healer",
                "EDU*4",
                (10, 40),
                &[
                    "First Aid",
                    "Medicine",
                    "Natural World",
                    "Science (Biology)",
                    "Psychology",
                    "Listen",
                    "interpersonal",
                    "any",
                ],
            ),
            (
                "Soldier",
                "EDU*2+DEX|STR*2",
                (5, 25),
                &[
                    "Climb|Swim",
                    "Dodge",
                    "Fighting",
                    "Firearms",
                    "Stealth",
                    "Survival",
                    "First Aid",
                    "any",
                ],
            ),
            (
                "Thief",
                "EDU*2+DEX*2",
                (5, 30),
                &[
                    "Appraise",
                    "Climb",
                    "Locksmith",
                    "Sleight of Hand",
                    "Stealth",
                    "Spot Hidden",
                    "interpersonal",
                    "any",
                ],
            ),
            (
                "Ranger",
                "EDU*2+DEX|STR*2",
                (5, 25),
                &[
                    "Navigate",
                    "Natural World",
                    "Survival",
                    "Track",
                    "Firearms",
                    "Stealth",
                    "Listen",
                    "any",
                ],
            ),
            (
                "Mechanic",
                "EDU*4",
                (9, 30),
                &[
                    "Electrical Repair",
                    "Mechanical Repair",
                    "Operate Heavy Machinery",
                    "Drive Auto",
                    "Science",
                    "Spot Hidden",
                    "Locksmith",
                    "any",
                ],
            ),
        ]
    } else {
        &[
            (
                "Antiquarian",
                "EDU*4",
                (30, 70),
                &[
                    "Appraise",
                    "Art/Craft",
                    "History",
                    "Library Use",
                    "Language",
                    "interpersonal",
                    "Spot Hidden",
                    "any",
                ],
            ),
            (
                "Author",
                "EDU*4",
                (9, 30),
                &[
                    "Art/Craft (Literature)",
                    "History",
                    "Library Use",
                    "Natural World|Occult",
                    "Language",
                    "Language (Own)",
                    "Psychology",
                    "any",
                ],
            ),
            (
                "Clergy",
                "EDU*4",
                (9, 60),
                &[
                    "Accounting",
                    "History",
                    "Library Use",
                    "Listen",
                    "Language",
                    "interpersonal",
                    "Psychology",
                    "any",
                ],
            ),
            (
                "Dilettante",
                "EDU*2+APP*2",
                (50, 99),
                &[
                    "Art/Craft",
                    "Firearms",
                    "Language",
                    "Ride",
                    "interpersonal",
                    "any",
                    "any",
                    "any",
                ],
            ),
            (
                "Doctor of Medicine",
                "EDU*4",
                (30, 80),
                &[
                    "First Aid",
                    "Language (Latin)",
                    "Medicine",
                    "Psychology",
                    "Science (Biology)",
                    "Science (Pharmacy)",
                    "any",
                    "any",
                ],
            ),
            (
                "Journalist",
                "EDU*4",
                (9, 30),
                &[
                    "Art/Craft (Photography)",
                    "History",
                    "Library Use",
                    "Language (Own)",
                    "interpersonal",
                    "Psychology",
                    "any",
                    "any",
                ],
            ),
            (
                "Lawyer",
                "EDU*4",
                (30, 80),
                &[
                    "Accounting",
                    "Law",
                    "Library Use",
                    "interpersonal",
                    "interpersonal",
                    "Psychology",
                    "any",
                    "any",
                ],
            ),
            (
                "Librarian",
                "EDU*4",
                (9, 35),
                &[
                    "Accounting",
                    "Library Use",
                    "Language",
                    "Language (Own)",
                    "any",
                    "any",
                    "any",
                    "any",
                ],
            ),
            (
                "Nurse",
                "EDU*4",
                (9, 30),
                &[
                    "First Aid",
                    "Listen",
                    "Medicine",
                    "interpersonal",
                    "Psychology",
                    "Science (Biology)",
                    "Science (Chemistry)",
                    "Spot Hidden",
                ],
            ),
            (
                "Parapsychologist",
                "EDU*4",
                (9, 30),
                &[
                    "Anthropology",
                    "Art/Craft (Photography)",
                    "History",
                    "Library Use",
                    "Occult",
                    "Language",
                    "Psychology",
                    "any",
                ],
            ),
            (
                "Police Detective",
                "EDU*2+DEX|STR*2",
                (20, 50),
                &[
                    "Art/Craft (Acting)|Disguise",
                    "Firearms",
                    "Law",
                    "Listen",
                    "interpersonal",
                    "Psychology",
                    "Spot Hidden",
                    "any",
                ],
            ),
            (
                "Private Investigator",
                "EDU*2+DEX|STR*2",
                (9, 30),
                &[
                    "Art/Craft (Photography)",
                    "Disguise",
                    "Law",
                    "Library Use",
                    "interpersonal",
                    "Psychology",
                    "Spot Hidden",
                    "any",
                ],
            ),
            (
                "Professor",
                "EDU*4",
                (20, 70),
                &[
                    "Library Use",
                    "Language",
                    "Language (Own)",
                    "Psychology",
                    "any",
                    "any",
                    "any",
                    "any",
                ],
            ),
            (
                "Soldier",
                "EDU*2+DEX|STR*2",
                (9, 30),
                &[
                    "Climb|Swim",
                    "Dodge",
                    "Fighting",
                    "Firearms",
                    "Stealth",
                    "Survival",
                    "First Aid|Mechanical Repair|Language",
                    "First Aid|Mechanical Repair|Language",
                ],
            ),
        ]
    };
    rows.iter()
        .map(|row| {
            (
                row.0.to_string(),
                row.1.to_string(),
                row.2,
                row.3.iter().map(|skill| (*skill).to_string()).collect(),
            )
        })
        .collect()
}

fn percentile_points(formula: &str, chars: &BTreeMap<String, i64>) -> i64 {
    let mut total = 0;
    for term in formula.replace(' ', "").split('+') {
        let (names, mult) = term.split_once('*').unwrap_or((term, "1"));
        let best = names
            .split('|')
            .map(|name| chars.get(name).copied().unwrap_or(0))
            .max()
            .unwrap_or(0);
        total += best * as_int(Some(&json!(mult)), 1);
    }
    total
}

fn percentile_matches(token: &str, skill: &str) -> bool {
    if token == "any" {
        return skill != "Cthulhu Mythos";
    }
    if token == "interpersonal" {
        return ["Charm", "Fast Talk", "Intimidate", "Persuade"].contains(&skill);
    }
    if token.contains('|') {
        return token.split('|').any(|part| percentile_matches(part, skill));
    }
    if token == "Language" {
        return skill.starts_with("Language (") && skill != "Language (Own)";
    }
    if [
        "Art/Craft",
        "Science",
        "Fighting",
        "Firearms",
        "Pilot",
        "Survival",
    ]
    .contains(&token)
    {
        return skill == token || skill.starts_with(&format!("{token} ("));
    }
    skill == token
}

fn percentile_cover(tokens: &[String], picked: &[String]) -> Vec<String> {
    let mut left = picked.to_vec();
    let mut missing = vec![];
    let mut order = tokens.to_vec();
    order.sort_by_key(|token| {
        (
            token == "any",
            token == "interpersonal" || token.contains('|'),
            token.clone(),
        )
    });
    for token in order {
        if let Some(index) = left
            .iter()
            .position(|skill| percentile_matches(&token, skill))
        {
            left.remove(index);
        } else {
            missing.push(token);
        }
    }
    missing
}

fn percentile_token_label(token: &str) -> String {
    if token == "interpersonal" {
        return "one of Charm, Fast Talk, Intimidate or Persuade".into();
    }
    if token == "any" {
        return "any one other skill".into();
    }
    if token == "Language" {
        return "a Language (Other)".into();
    }
    if token.contains('|') {
        return token.split('|').collect::<Vec<_>>().join(" or ");
    }
    if ["Art/Craft", "Science", "Fighting", "Firearms"].contains(&token) {
        let article = if matches!(token.chars().next(), Some('A' | 'E' | 'I' | 'O' | 'U')) {
            "an"
        } else {
            "a"
        };
        return format!("{article} {token} speciality");
    }
    token.to_string()
}

fn check_percentile(profile: &Value, draft: &Value, roll: Option<&str>, rng: &mut Rng) -> Check {
    let mut result = Check::new(draft);
    let brp = percentile_brp(profile);
    let rules = creation_rules(profile);
    need_name(&mut result, "investigator");
    if roll == Some("characteristics") {
        let mut chars = Map::new();
        for name in percentile_chars() {
            let value = if percentile_two_d6(name) {
                (rng.randint(1, 6) + rng.randint(1, 6) + 6) * 5
            } else {
                (0..3).map(|_| rng.randint(1, 6)).sum::<i64>() * 5
            };
            chars.insert(name.into(), json!(value));
        }
        result
            .sheet
            .insert("characteristics".into(), Value::Object(chars));
        result.sheet.insert("method".into(), json!("rolled"));
    }
    if roll == Some("luck") {
        let mut luck = (0..3).map(|_| rng.randint(1, 6)).sum::<i64>() * 5;
        if (15..=19).contains(&as_int(result.sheet.get("age"), 25)) {
            luck = luck.max((0..3).map(|_| rng.randint(1, 6)).sum::<i64>() * 5);
        }
        result.sheet.insert("luck".into(), json!(luck));
    }
    let mut chars = ratings(&result.sheet, "characteristics");
    for name in percentile_chars() {
        chars.entry(name.to_string()).or_insert(50);
    }
    let mut stored = BTreeMap::new();
    for name in percentile_chars() {
        stored.insert(name.to_string(), chars.get(name).copied().unwrap_or(50));
    }
    result
        .sheet
        .insert("characteristics".into(), map_i64(stored.clone()));
    let age = as_int(result.sheet.get("age"), 25);
    result.sheet.insert("age".into(), json!(age));
    let bands = [
        (15, 19, 0, 0, 10, 0),
        (20, 39, 0, 0, 0, 0),
        (40, 49, 5, 5, 0, 1),
        (50, 59, 10, 10, 0, 2),
        (60, 69, 20, 15, 0, 3),
        (70, 79, 40, 20, 0, 4),
        (80, 89, 80, 25, 0, 5),
    ];
    let mut band = bands
        .iter()
        .find(|row| row.0 <= age && age <= row.1)
        .copied();
    if band.is_none() {
        result.issue("Age must be 15–89.");
        band = Some(bands[1]);
    }
    let band = band.unwrap();
    let method = {
        let value = sheet_str(&result.sheet, "method");
        if value.is_empty() {
            "points".into()
        } else {
            value
        }
    };
    result.sheet.insert("method".into(), json!(method.clone()));
    for name in percentile_chars() {
        let low = if percentile_two_d6(name) { 40 } else { 15 };
        let value = stored.get(name).copied().unwrap_or(50);
        if !(low - band.2 - band.3 - band.4..=90).contains(&value) {
            result.issue(format!("{name} {value} is outside {low}–90."));
        }
        if value % 5 != 0 && method == "rolled" {
            result.issue(format!("Rolled {name} should be a multiple of 5."));
        }
    }
    if method == "points" {
        let deduct = band.2 + band.3 + band.4;
        result.budget(
            "Characteristic points",
            stored.values().sum::<i64>() as f64,
            (as_int(rules.get("characteristic_points"), 460) - deduct) as f64,
            "characteristics",
        );
    }
    let luck = as_int(result.sheet.get("luck"), 0);
    if !(15..=90).contains(&luck) {
        result.issue("Roll Luck (3D6×5).");
    }
    let hp = (stored["CON"] + stored["SIZ"]) / 10;
    result.sheet.insert("hp".into(), json!(hp));
    result.sheet.insert("max_hp".into(), json!(hp));
    result
        .sheet
        .insert("magic_points".into(), json!(stored["POW"] / 5));
    result
        .sheet
        .insert("max_magic_points".into(), json!(stored["POW"] / 5));
    result.sheet.insert("sanity".into(), json!(stored["POW"]));
    result
        .sheet
        .insert("max_sanity".into(), json!(stored["POW"]));
    let mov = if stored["DEX"] < stored["SIZ"] && stored["STR"] < stored["SIZ"] {
        7
    } else if stored["DEX"] > stored["SIZ"] && stored["STR"] > stored["SIZ"] {
        9
    } else {
        8
    };
    result
        .sheet
        .insert("mov".into(), json!((mov - band.5).max(1)));
    let total = stored["STR"] + stored["SIZ"];
    let build_table = [
        (64, -2, "-2"),
        (84, -1, "-1"),
        (124, 0, "None"),
        (164, 1, "+1D4"),
        (204, 2, "+1D6"),
        (284, 3, "+2D6"),
        (364, 4, "+3D6"),
    ];
    let (build, bonus) = build_table
        .iter()
        .find(|row| total <= row.0)
        .map(|row| (row.1, row.2))
        .unwrap_or((5, "+4D6"));
    result.sheet.insert("build".into(), json!(build));
    result.sheet.insert("damage_bonus".into(), json!(bonus));
    let occupations = percentile_occupations(profile);
    let occ_names: Vec<&str> = occupations.iter().map(|row| row.0.as_str()).collect();
    let chosen = check_choice(&mut result, "occupation", &occ_names, "Occupation");
    let spec = if chosen {
        occupations
            .iter()
            .find(|row| row.0 == sheet_str(&result.sheet, "occupation"))
    } else {
        None
    };
    let occ_points = spec
        .map(|row| percentile_points(&row.1, &stored))
        .unwrap_or(0);
    let interest = stored["INT"] * 2;
    let raw = ratings(&result.sheet, "skills");
    let mut skills = BTreeMap::new();
    for (name, _) in percentile_skills() {
        let base = percentile_base(name, &stored).unwrap_or(0);
        skills.insert(
            (*name).to_string(),
            raw.get(*name).copied().unwrap_or(base).max(0),
        );
    }
    for (name, value) in &raw {
        if skills.contains_key(name) {
            continue;
        }
        if percentile_base(name, &stored).is_none() {
            result.issue(format!(
                "{name} is not a Call of Cthulhu skill (name a speciality like Science (Astronomy))."
            ));
            continue;
        }
        skills.insert(name.clone(), *value);
    }
    let picked: Vec<String> = text_list(&result.sheet, "occupation_skills")
        .into_iter()
        .filter(|name| name != "Credit Rating")
        .collect();
    for name in &picked {
        skills
            .entry(name.clone())
            .or_insert_with(|| percentile_base(name, &stored).unwrap_or(0));
    }
    result
        .sheet
        .insert("occupation_skills".into(), strings_json(&picked));
    let mut spent_occ = 0;
    let mut spent_int = 0;
    for (name, value) in &skills {
        let base = percentile_base(name, &stored).unwrap_or(0);
        if name == "Cthulhu Mythos" {
            if *value != 0 {
                result.issue("Cthulhu Mythos starts at 0; no investigator begins knowing.");
            }
            continue;
        }
        if *value > 99 {
            result.issue(format!("{name} cannot exceed 99."));
        }
        if *value < base {
            result.issue(format!("{name} cannot go below its base {base}%."));
            continue;
        }
        let gain = value - base;
        if picked.iter().any(|row| row == name) || name == "Credit Rating" {
            spent_occ += gain;
        } else {
            spent_int += gain;
        }
    }
    let overflow = (spent_occ - occ_points).max(0);
    if let Some(spec) = spec {
        if picked.len() != 8 {
            result.issue(format!(
                "Choose 8 occupation skills ({} chosen).",
                picked.len()
            ));
        }
        for token in percentile_cover(&spec.3, &picked) {
            result.issue(format!(
                "{} needs {} among its skills.",
                sheet_str(&result.sheet, "occupation"),
                percentile_token_label(&token)
            ));
        }
        let credit = skills.get("Credit Rating").copied().unwrap_or(0);
        if !(spec.2 .0..=spec.2 .1).contains(&credit) {
            result.issue(format!(
                "Credit Rating for a {} must be {}–{} (it is {credit}).",
                sheet_str(&result.sheet, "occupation"),
                spec.2 .0,
                spec.2 .1
            ));
        }
        result.budget(
            "Occupation points",
            spent_occ.min(occ_points) as f64,
            occ_points as f64,
            "skills",
        );
    }
    result.budget(
        "Personal interest points",
        (spent_int + overflow) as f64,
        interest as f64,
        "skills",
    );
    let mut kept = Map::new();
    for (name, value) in &skills {
        if *value != 0 || name == "Credit Rating" || name == "Cthulhu Mythos" {
            kept.insert(name.clone(), json!(value));
        }
    }
    result.sheet.insert("skills".into(), Value::Object(kept));
    let credit = skills.get("Credit Rating").copied().unwrap_or(0);
    let (level, cash, assets) = percentile_wealth(credit, brp);
    result.sheet.insert("spending_level".into(), json!(level));
    result.sheet.insert("cash".into(), json!(cash));
    result.sheet.insert("assets".into(), json!(assets));
    let mut weapons: Vec<Value> = result
        .sheet
        .get("weapons")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|row| {
            row.as_object()
                .and_then(|map| map.get("name"))
                .and_then(Value::as_str)
                .map(|name| !name.is_empty())
                .unwrap_or(false)
        })
        .collect();
    if !weapons.iter().any(|row| {
        row.get("name")
            .and_then(Value::as_str)
            .map(|name| name.to_lowercase().starts_with("unarmed"))
            .unwrap_or(false)
    }) {
        weapons.insert(
            0,
            json!({
                "name": "Unarmed",
                "skill": "Fighting (Brawl)",
                "damage": format!("1D3{}", if bonus == "None" || bonus == "0" { "" } else { "+DB" }),
                "range": "—",
                "attacks": "1",
                "ammo": "—",
                "malf": "—"
            }),
        );
    }
    result.sheet.insert("weapons".into(), json!(weapons));
    let gear = text_list(&result.sheet, "gear");
    result.sheet.insert("gear".into(), strings_json(&gear));
    let story = result
        .sheet
        .get("backstory")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut backstory = Map::new();
    for (key, value) in story {
        let text = value.as_str().unwrap_or("").to_string();
        if !text.trim().is_empty() {
            backstory.insert(key, json!(text));
        }
    }
    if backstory.is_empty() {
        result.issue(
            "Write at least one backstory entry (ideology, people, places, possessions or traits).",
        );
    }
    result
        .sheet
        .insert("backstory".into(), Value::Object(backstory));
    result
}

fn percentile_wealth(credit: i64, brp: bool) -> (String, String, String) {
    if brp {
        let level = if credit <= 0 {
            "Destitute"
        } else if credit < 10 {
            "Poor"
        } else if credit < 50 {
            "Comfortable"
        } else {
            "Wealthy"
        };
        return (
            level.into(),
            format!("{} coin", credit * 2),
            format!("{} coin in property and goods", credit * 20),
        );
    }
    if credit <= 0 {
        return (
            "Penniless ($0.50/day)".into(),
            "$0.50".into(),
            "None".into(),
        );
    }
    if credit <= 9 {
        return (
            "Poor ($2/day)".into(),
            format!("${credit}"),
            format!("${}", comma_int(credit * 10)),
        );
    }
    if credit <= 49 {
        return (
            "Average ($10/day)".into(),
            format!("${}", credit * 2),
            format!("${}", comma_int(credit * 50)),
        );
    }
    if credit <= 89 {
        return (
            "Wealthy ($50/day)".into(),
            format!("${}", credit * 5),
            format!("${}", comma_int(credit * 500)),
        );
    }
    if credit <= 98 {
        return (
            "Rich ($250/day)".into(),
            format!("${}", comma_int(credit * 20)),
            format!("${}", comma_int(credit * 2000)),
        );
    }
    (
        "Super rich ($5,000/day)".into(),
        "$50,000".into(),
        "$5,000,000+".into(),
    )
}

fn comma_int(value: i64) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let digits = value.abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    format!("{sign}{out}")
}

fn d20_mod(score: i64) -> i64 {
    (score - 10).div_euclid(2)
}

fn check_gurps(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "character");
    let rules = creation_rules(profile);
    let attr_cost = [("ST", 10), ("DX", 20), ("IQ", 20), ("HT", 10)];
    let secondary_cost = [("HP", 2), ("Will", 5), ("Per", 5), ("FP", 3)];
    let raw = ratings(&result.sheet, "attributes");
    let mut attrs = BTreeMap::new();
    for (name, _) in attr_cost {
        attrs.insert(name.to_string(), raw.get(name).copied().unwrap_or(10));
    }
    let mut spent = attr_cost
        .iter()
        .map(|(name, cost)| (attrs[*name] - 10) * cost)
        .sum::<i64>();
    for (name, value) in &attrs {
        if !(7..=20).contains(value) {
            result.issue(format!("{name} {value} is outside a hero's 7–20."));
        }
    }
    let sec = ratings(&result.sheet, "secondary");
    for name in sec.keys() {
        if !secondary_cost.iter().any(|row| row.0 == name)
            && name != "Basic Speed"
            && name != "Basic Move"
        {
            result.issue(format!("{name} is not a secondary characteristic."));
        }
    }
    spent += secondary_cost
        .iter()
        .map(|(name, cost)| sec.get(*name).copied().unwrap_or(0) * cost)
        .sum::<i64>();
    spent += (sec.get("Basic Speed").copied().unwrap_or(0)
        + sec.get("Basic Move").copied().unwrap_or(0))
        * 5;
    let hp = attrs["ST"] + sec.get("HP").copied().unwrap_or(0);
    let will = attrs["IQ"] + sec.get("Will").copied().unwrap_or(0);
    let per = attrs["IQ"] + sec.get("Per").copied().unwrap_or(0);
    let fp = attrs["HT"] + sec.get("FP").copied().unwrap_or(0);
    let speed = (attrs["HT"] + attrs["DX"]) as f64 / 4.0
        + sec.get("Basic Speed").copied().unwrap_or(0) as f64 * 0.25;
    let mv = speed as i64 + sec.get("Basic Move").copied().unwrap_or(0);
    if (sec.get("HP").copied().unwrap_or(0) as f64).abs() > attrs["ST"] as f64 * 0.3 {
        result.issue("HP may differ from ST by at most ±30%.");
    }
    let adv = gurps_traits(&text_list(&result.sheet, "advantages"));
    let dis = gurps_traits(&text_list(&result.sheet, "disadvantages"));
    let quirks = text_list(&result.sheet, "quirks");
    for (name, cost) in &adv {
        if *cost <= 0 {
            result.issue(format!("Give {name} its point cost, e.g. {name} [15]."));
        }
    }
    for (name, cost) in &dis {
        if *cost >= 0 {
            result.issue(format!("Give {name} its negative cost, e.g. {name} [-10]."));
        }
    }
    let dis_total: i64 = dis.iter().map(|row| row.1).sum();
    let limit = as_int(rules.get("disadvantage_limit"), -50);
    if dis_total < limit {
        result.issue(format!(
            "Disadvantages total {dis_total}; the limit is {limit}."
        ));
    }
    if quirks.len() > 5 {
        result.issue("At most five quirks.");
    }
    spent += adv.iter().map(|row| row.1).sum::<i64>() + dis_total - quirks.len() as i64;
    let combat_reflexes = adv
        .iter()
        .any(|(name, _)| name.to_lowercase().starts_with("combat reflexes"));
    let points = ratings(&result.sheet, "skill_points");
    let skills = gurps_skills();
    let mut base = HashMap::new();
    base.insert("ST", attrs["ST"]);
    base.insert("DX", attrs["DX"]);
    base.insert("IQ", attrs["IQ"]);
    base.insert("HT", attrs["HT"]);
    base.insert("Will", will);
    base.insert("Per", per);
    let mut levels = BTreeMap::new();
    for (name, pts) in &points {
        let Some((_, attr, diff)) = skills.iter().find(|row| row.0 == name) else {
            result.issue(format!("{name} is not on this skill list."));
            continue;
        };
        if ![0, 1, 2].contains(pts) && pts % 4 != 0 {
            result.issue(format!("{name}: skills cost 1, 2, 4, 8, 12 … points."));
        }
        if let Some(level) = gurps_skill_level(*pts, base[attr], diff) {
            levels.insert(name.clone(), level);
            spent += pts;
        }
    }
    let total = as_int(rules.get("points"), 150);
    result.budget("Character points", spent as f64, total as f64, "attributes");
    let melee = [
        "Axe/Mace",
        "Brawling",
        "Broadsword",
        "Judo",
        "Karate",
        "Knife",
        "Rapier",
        "Shortsword",
        "Smallsword",
        "Spear",
        "Two-Handed Sword",
        "Wrestling",
    ];
    let melee_levels: Vec<i64> = levels
        .iter()
        .filter(|(name, _)| melee.contains(&name.as_str()))
        .map(|(_, level)| *level)
        .collect();
    let parry = melee_levels
        .iter()
        .max()
        .map(|level| level / 2 + 3 + i64::from(combat_reflexes));
    let block = levels
        .get("Shield")
        .map(|level| level / 2 + 3 + i64::from(combat_reflexes));
    let dodge = speed as i64 + 3 + i64::from(combat_reflexes);
    let mut stats = json!({
        "Will": will,
        "Per": per,
        "Basic Speed": speed,
        "Basic Move": mv,
        "Dodge": dodge,
        "HP": hp,
        "FP": fp
    });
    if let Some(parry) = parry {
        stats["Parry"] = json!(parry);
    }
    if let Some(block) = block {
        stats["Block"] = json!(block);
    }
    result
        .sheet
        .insert("attributes".into(), map_i64(attrs.clone()));
    result.sheet.insert(
        "secondary".into(),
        map_i64(sec.into_iter().filter(|(_, value)| *value != 0).collect()),
    );
    result.sheet.insert(
        "skill_points".into(),
        map_i64(
            points
                .into_iter()
                .filter(|(_, value)| *value != 0)
                .collect(),
        ),
    );
    result.sheet.insert("skills".into(), map_i64(levels));
    result.sheet.insert("stats".into(), stats);
    result.sheet.insert("hp".into(), json!(hp));
    result.sheet.insert("max_hp".into(), json!(hp));
    result.sheet.insert("fp".into(), json!(fp));
    let st = attrs["ST"].clamp(7, 20);
    let (thrust, swing) = gurps_damage(st);
    result.sheet.insert("thrust".into(), json!(thrust));
    result.sheet.insert("swing".into(), json!(swing));
    result.sheet.insert(
        "advantages".into(),
        json!(adv
            .iter()
            .map(|(n, c)| format!("{n} [{c}]"))
            .collect::<Vec<_>>()),
    );
    result.sheet.insert(
        "disadvantages".into(),
        json!(dis
            .iter()
            .map(|(n, c)| format!("{n} [{c}]"))
            .collect::<Vec<_>>()),
    );
    result.sheet.insert("quirks".into(), strings_json(&quirks));
    result.sheet.insert("points".into(), json!(total));
    result
        .sheet
        .insert("points_left".into(), json!(total - spent));
    let gear = text_list(&result.sheet, "gear");
    result.sheet.insert("gear".into(), strings_json(&gear));
    result
}

fn gurps_traits(lines: &[String]) -> Vec<(String, i64)> {
    lines
        .iter()
        .map(|line| {
            if let Some(open) = line.rfind('[') {
                if let Some(close) = line.rfind(']') {
                    if close == line.len() - 1 && open < close {
                        if let Ok(cost) = line[open + 1..close].trim().parse() {
                            return (line[..open].trim().to_string(), cost);
                        }
                    }
                }
            }
            (line.clone(), 0)
        })
        .collect()
}

fn gurps_skill_level(points: i64, attr: i64, difficulty: &str) -> Option<i64> {
    if points <= 0 {
        return None;
    }
    let step = if points == 1 {
        0
    } else if points < 4 {
        1
    } else if points < 8 {
        2
    } else {
        3 + (points - 8) / 4
    };
    let diff = match difficulty {
        "E" => 0,
        "A" => -1,
        "H" => -2,
        _ => -3,
    };
    Some(attr + diff + step)
}

fn gurps_damage(st: i64) -> (&'static str, &'static str) {
    match st {
        7 | 8 => ("1d-3", "1d-2"),
        9 => ("1d-2", "1d-1"),
        10 => ("1d-2", "1d"),
        11 => ("1d-1", "1d+1"),
        12 => ("1d-1", "1d+2"),
        13 => ("1d", "2d-1"),
        14 => ("1d", "2d"),
        15 => ("1d+1", "2d+1"),
        16 => ("1d+1", "2d+2"),
        17 => ("1d+2", "3d-1"),
        18 => ("1d+2", "3d"),
        19 => ("2d-1", "3d+1"),
        _ => ("2d-1", "3d+2"),
    }
}

fn gurps_skills() -> &'static [(&'static str, &'static str, &'static str)] {
    &[
        ("Acrobatics", "DX", "H"),
        ("Acting", "IQ", "A"),
        ("Area Knowledge", "IQ", "E"),
        ("Axe/Mace", "DX", "A"),
        ("Bow", "DX", "A"),
        ("Brawling", "DX", "E"),
        ("Broadsword", "DX", "A"),
        ("Camouflage", "IQ", "E"),
        ("Carousing", "HT", "E"),
        ("Climbing", "DX", "A"),
        ("Computer Operation", "IQ", "E"),
        ("Criminology", "IQ", "A"),
        ("Diagnosis", "IQ", "H"),
        ("Diplomacy", "IQ", "H"),
        ("Driving", "DX", "A"),
        ("Electronics Repair", "IQ", "A"),
        ("Fast-Talk", "IQ", "A"),
        ("First Aid", "IQ", "E"),
        ("Forensics", "IQ", "H"),
        ("Guns (Pistol)", "DX", "E"),
        ("Guns (Rifle)", "DX", "E"),
        ("Hidden Lore", "IQ", "A"),
        ("Hiking", "HT", "A"),
        ("History", "IQ", "H"),
        ("Holdout", "IQ", "A"),
        ("Intimidation", "Will", "A"),
        ("Interrogation", "IQ", "A"),
        ("Judo", "DX", "H"),
        ("Karate", "DX", "H"),
        ("Knife", "DX", "E"),
        ("Law", "IQ", "H"),
        ("Leadership", "IQ", "A"),
        ("Lockpicking", "IQ", "A"),
        ("Mechanic", "IQ", "A"),
        ("Naturalist", "IQ", "H"),
        ("Navigation", "IQ", "A"),
        ("Observation", "Per", "A"),
        ("Occultism", "IQ", "A"),
        ("Physician", "IQ", "H"),
        ("Pickpocket", "DX", "H"),
        ("Rapier", "DX", "A"),
        ("Research", "IQ", "A"),
        ("Riding", "DX", "A"),
        ("Running", "HT", "A"),
        ("Savoir-Faire", "IQ", "E"),
        ("Search", "Per", "A"),
        ("Shadowing", "IQ", "A"),
        ("Shield", "DX", "E"),
        ("Shortsword", "DX", "A"),
        ("Smallsword", "DX", "A"),
        ("Spear", "DX", "A"),
        ("Stealth", "DX", "A"),
        ("Streetwise", "IQ", "A"),
        ("Survival", "Per", "A"),
        ("Swimming", "HT", "E"),
        ("Tactics", "IQ", "H"),
        ("Thaumatology", "IQ", "VH"),
        ("Thrown Weapon (Knife)", "DX", "E"),
        ("Tracking", "Per", "A"),
        ("Traps", "IQ", "A"),
        ("Two-Handed Sword", "DX", "A"),
        ("Wrestling", "DX", "A"),
    ]
}

fn check_storyteller(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "character");
    let vampire = storyteller_vampire(profile);
    let rules = creation_rules(profile);
    let nums = storyteller_numbers(vampire, &rules);
    let mut freebies = 0i64;
    let archetypes = storyteller_archetypes();
    check_choice(&mut result, "nature", &archetypes, "Nature");
    check_choice(&mut result, "demeanor", &archetypes, "Demeanor");
    let mut clan = None;
    if vampire && check_choice(&mut result, "clan", &storyteller_clan_names(), "Clan") {
        clan = Some(sheet_str(&result.sheet, "clan"));
    }
    let attr_groups = storyteller_bucket(
        &storyteller_names(profile, "attributes", &storyteller_attr_fallback()),
        &storyteller_attr_groups(),
    );
    let ability_groups = storyteller_bucket(
        &storyteller_names(profile, "abilities", &storyteller_ability_fallback()),
        &storyteller_ability_groups(),
    );
    let ability_names: Vec<String> = ability_groups
        .iter()
        .flat_map(|row| row.1.clone())
        .collect();
    let attr_priorities = storyteller_priorities(&nums.attributes, attr_groups.len());
    let ability_priorities = storyteller_priorities(&nums.abilities, ability_groups.len());
    let rated = ratings(&result.sheet, "attributes");
    let mut attrs = BTreeMap::new();
    let mut attr_spends = vec![];
    for (group, names) in &attr_groups {
        let mut spend = 0;
        for name in names {
            let base = if name == "Appearance" && clan.as_deref() == Some("Nosferatu") {
                0
            } else {
                1
            };
            let value = rated.get(name).copied().unwrap_or(base);
            if clan.as_deref() == Some("Nosferatu") && name == "Appearance" && value != 0 {
                result.issue("Nosferatu Appearance is always 0.");
            }
            if !(base..=5).contains(&value) {
                result.issue(format!("{name} must be {base}–5."));
            }
            attrs.insert(name.clone(), value);
            spend += (value - base).max(0);
        }
        attr_spends.push((group.clone(), spend));
    }
    for name in rated.keys() {
        if !attrs.contains_key(name) {
            result.issue(format!("{name} is not an Attribute."));
        }
    }
    freebies +=
        storyteller_priority_spend(&mut result, &attr_spends, &attr_priorities, "Attributes", 5);
    result.sheet.insert("attributes".into(), map_i64(attrs));
    let rated = ratings(&result.sheet, "skills");
    let mut abilities = BTreeMap::new();
    let mut ability_spends = vec![];
    let mut over = 0;
    for (group, names) in &ability_groups {
        let mut spend = 0;
        for name in names {
            let value = rated.get(name).copied().unwrap_or(0);
            if !(0..=5).contains(&value) {
                result.issue(format!("{name} must be 0–5."));
            }
            if value > 3 {
                over += value - 3;
            }
            if value != 0 {
                abilities.insert(name.clone(), value);
            }
            spend += value.min(3);
        }
        ability_spends.push((group.clone(), spend));
    }
    for name in rated.keys() {
        if !ability_names.iter().any(|row| row == name) {
            result.issue(format!("{name} is not an Ability."));
        }
    }
    freebies += storyteller_priority_spend(
        &mut result,
        &ability_spends,
        &ability_priorities,
        "Abilities",
        2,
    );
    freebies += over * 2;
    result.sheet.insert("skills".into(), map_i64(abilities));
    if vampire {
        let disc: BTreeMap<_, _> = ratings(&result.sheet, "disciplines")
            .into_iter()
            .filter(|(_, value)| *value != 0)
            .collect();
        let allowed = storyteller_clan_disciplines(clan.as_deref().unwrap_or(""));
        let published = storyteller_names(profile, "disciplines", &storyteller_all_disciplines());
        for name in disc.keys() {
            if !allowed.is_empty() && !allowed.iter().any(|row| row == name) {
                result.issue(format!(
                    "{name} is not a {} clan Discipline; buy out-of-clan powers with experience.",
                    clan.clone().unwrap_or_default()
                ));
            }
            if !published.iter().any(|row| row == name) {
                result.issue(format!("{name} is not a Discipline."));
            }
        }
        let total: i64 = disc.values().sum();
        result.budget(
            "Disciplines",
            total.min(nums.disciplines) as f64,
            nums.disciplines as f64,
            "disciplines",
        );
        freebies += (total - nums.disciplines).max(0) * 7;
        result.sheet.insert("disciplines".into(), map_i64(disc));
    }
    let bgs: BTreeMap<_, _> = ratings(&result.sheet, "backgrounds")
        .into_iter()
        .filter(|(_, value)| *value != 0)
        .collect();
    let allowed_bg = storyteller_backgrounds(profile, vampire);
    for (name, value) in &bgs {
        if !allowed_bg.iter().any(|row| row == name) {
            result.issue(format!(
                "{name} is not a Background{}.",
                if vampire { "" } else { " for mortals" }
            ));
        }
        if *value > 5 {
            result.issue(format!("{name} cannot exceed 5."));
        }
    }
    let total: i64 = bgs.values().sum();
    result.budget(
        "Backgrounds",
        total.min(nums.backgrounds) as f64,
        nums.backgrounds as f64,
        "backgrounds",
    );
    freebies += (total - nums.backgrounds).max(0);
    result
        .sheet
        .insert("backgrounds".into(), map_i64(bgs.clone()));
    let raw = ratings(&result.sheet, "virtues");
    let virtue_names = storyteller_names(
        profile,
        "virtues",
        &["Conscience".into(), "Self-Control".into(), "Courage".into()],
    );
    let mut virtues = BTreeMap::new();
    for name in &virtue_names {
        let value = raw.get(name).copied().unwrap_or(1);
        if !(1..=5).contains(&value) {
            result.issue(format!("{name} must be 1–5."));
        }
        virtues.insert(name.clone(), value);
    }
    let total: i64 = virtues.values().map(|value| value - 1).sum();
    result.budget(
        "Virtues",
        total.min(nums.virtues) as f64,
        nums.virtues as f64,
        "virtues",
    );
    freebies += (total - nums.virtues).max(0) * 2;
    result
        .sheet
        .insert("virtues".into(), map_i64(virtues.clone()));
    let humanity_bonus = as_int(result.sheet.get("humanity_bonus"), 0).max(0);
    let willpower_bonus = as_int(result.sheet.get("willpower_bonus"), 0).max(0);
    let humanity_from = storyteller_names(
        profile,
        "humanity_from",
        &["Conscience".into(), "Self-Control".into()],
    );
    let willpower_from = storyteller_names(profile, "willpower_from", &["Courage".into()]);
    let humanity = (humanity_from
        .iter()
        .map(|name| virtues.get(name).copied().unwrap_or(0))
        .sum::<i64>()
        + humanity_bonus)
        .min(10);
    let willpower = (willpower_from
        .iter()
        .map(|name| virtues.get(name).copied().unwrap_or(0))
        .sum::<i64>()
        + willpower_bonus)
        .min(10);
    freebies += humanity_bonus + willpower_bonus;
    let merits = storyteller_costed(&text_list(&result.sheet, "merits"));
    let flaws = storyteller_costed(&text_list(&result.sheet, "flaws"));
    let flaw_points: i64 = flaws.iter().map(|row| row.1).sum();
    if flaw_points > 7 {
        result.issue("Flaws give at most 7 freebie points.");
    }
    freebies += merits.iter().map(|row| row.1).sum::<i64>();
    let available = nums.freebies + flaw_points.min(7);
    result.budget("Freebie points", freebies as f64, available as f64, "bonus");
    result
        .sheet
        .insert("freebies_left".into(), json!(available - freebies));
    result.sheet.insert(
        "merits".into(),
        json!(merits
            .iter()
            .map(|(n, v)| format!("{n} ({v})"))
            .collect::<Vec<_>>()),
    );
    result.sheet.insert(
        "flaws".into(),
        json!(flaws
            .iter()
            .map(|(n, v)| format!("{n} ({v})"))
            .collect::<Vec<_>>()),
    );
    let mut pools = json!({"willpower": willpower, "humanity": humanity});
    if vampire {
        let gen_dots = bgs.get("Generation").copied().unwrap_or(0).min(5);
        let (generation, pool, per_turn) = match gen_dots {
            0 => (13, 10, 1),
            1 => (12, 11, 1),
            2 => (11, 12, 1),
            3 => (10, 13, 1),
            4 => (9, 14, 2),
            _ => (8, 15, 3),
        };
        pools["blood"] = json!(pool);
        result.sheet.insert("generation".into(), json!(generation));
        result
            .sheet
            .insert("blood_per_turn".into(), json!(per_turn));
        result.sheet.insert("blood".into(), json!(pool));
    }
    result.sheet.insert("pools".into(), pools);
    result.sheet.insert("willpower".into(), json!(willpower));
    result.sheet.insert("humanity".into(), json!(humanity));
    result.sheet.insert("hp".into(), json!(7));
    result.sheet.insert("max_hp".into(), json!(7));
    result.sheet.insert("health_marked".into(), json!(0));
    let gear = text_list(&result.sheet, "gear");
    result.sheet.insert("gear".into(), strings_json(&gear));
    result
}

struct StoryNums {
    attributes: Vec<i64>,
    abilities: Vec<i64>,
    disciplines: i64,
    backgrounds: i64,
    virtues: i64,
    freebies: i64,
}

fn storyteller_vampire(profile: &Value) -> bool {
    let rules = creation_rules(profile);
    if let Some(splat) = rules.get("splat") {
        return splat.as_str() == Some("vampire");
    }
    let text = format!(
        "{} {}",
        profile.get("id").and_then(Value::as_str).unwrap_or(""),
        profile.get("name").and_then(Value::as_str).unwrap_or("")
    )
    .to_lowercase();
    text.contains("vampire") || text.contains("masquerade")
}

fn storyteller_numbers(vampire: bool, rules: &Map<String, Value>) -> StoryNums {
    let mut nums = if vampire {
        StoryNums {
            attributes: vec![7, 5, 3],
            abilities: vec![13, 9, 5],
            disciplines: 3,
            backgrounds: 5,
            virtues: 7,
            freebies: 15,
        }
    } else {
        StoryNums {
            attributes: vec![6, 4, 3],
            abilities: vec![11, 7, 4],
            disciplines: 0,
            backgrounds: 5,
            virtues: 7,
            freebies: 21,
        }
    };
    if let Some(Value::Array(rows)) = rules.get("attributes") {
        if rows.iter().all(Value::is_number) {
            nums.attributes = rows.iter().map(|row| as_int(Some(row), 0)).collect();
        }
    }
    if let Some(Value::Array(rows)) = rules.get("abilities") {
        if rows.iter().all(Value::is_number) {
            nums.abilities = rows.iter().map(|row| as_int(Some(row), 0)).collect();
        }
    }
    if rules.contains_key("disciplines") {
        nums.disciplines = as_int(rules.get("disciplines"), nums.disciplines);
    }
    if rules.contains_key("backgrounds") {
        nums.backgrounds = as_int(rules.get("backgrounds"), nums.backgrounds);
    }
    if rules.contains_key("virtues") {
        nums.virtues = as_int(rules.get("virtues"), nums.virtues);
    }
    if rules.contains_key("freebies") {
        nums.freebies = as_int(rules.get("freebies"), nums.freebies);
    }
    nums
}

fn storyteller_names(profile: &Value, key: &str, fallback: &[String]) -> Vec<String> {
    let sheet = profile
        .get("procedures")
        .and_then(|doc| doc.get("sheet"))
        .and_then(Value::as_object);
    if let Some(sheet) = sheet {
        if sheet.values().any(|value| {
            value
                .as_array()
                .map(|rows| !rows.is_empty())
                .unwrap_or(false)
        }) {
            let names = string_list(sheet.get(key));
            if !names.is_empty() {
                return names;
            }
        }
    }
    let names = string_list(profile_rules(profile).get(key));
    if names.is_empty() {
        fallback.to_vec()
    } else {
        names
    }
}

fn storyteller_bucket(names: &[String], groups: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    let mut known = HashMap::new();
    for (group, members) in groups {
        for name in *members {
            known.insert(*name, *group);
        }
    }
    let mut out: Vec<(String, Vec<String>)> = groups
        .iter()
        .map(|(group, _)| ((*group).to_string(), vec![]))
        .collect();
    let mut other = vec![];
    for name in names {
        if let Some(group) = known.get(name.as_str()) {
            if let Some(row) = out.iter_mut().find(|row| row.0 == *group) {
                row.1.push(name.clone());
            }
        } else {
            other.push(name.clone());
        }
    }
    if !other.is_empty() {
        out.push(("Other".into(), other));
    }
    out.retain(|row| !row.1.is_empty());
    out
}

fn storyteller_priorities(base: &[i64], groups: usize) -> Vec<i64> {
    let mut out = base.to_vec();
    while out.len() < groups {
        out.push(0);
    }
    out.truncate(groups);
    out
}

fn storyteller_priority_spend(
    result: &mut Check,
    spends: &[(String, i64)],
    priorities: &[i64],
    what: &str,
    cost: i64,
) -> i64 {
    let groups: Vec<String> = spends.iter().map(|row| row.0.clone()).collect();
    let spend_of = |group: &str| {
        spends
            .iter()
            .find(|row| row.0 == group)
            .map(|row| row.1)
            .unwrap_or(0)
    };
    let mut best: Option<((i64, i64), Vec<i64>)> = None;
    for order in permutations(priorities) {
        let extra: i64 = groups
            .iter()
            .zip(order.iter())
            .map(|(group, priority)| (spend_of(group) - priority).max(0))
            .sum();
        let short: i64 = groups
            .iter()
            .zip(order.iter())
            .map(|(group, priority)| (priority - spend_of(group)).max(0))
            .sum();
        let key = (short, extra);
        if best.as_ref().map(|row| key < row.0).unwrap_or(true) {
            best = Some((key, order));
        }
    }
    let ((_, extra), order) = best.unwrap_or(((0, 0), priorities.to_vec()));
    for (group, priority) in groups.iter().zip(order.iter()) {
        result.budget(
            &format!("{what}: {group}"),
            spend_of(group).min(*priority) as f64,
            *priority as f64,
            &what.to_lowercase(),
        );
    }
    extra * cost
}

fn permutations(values: &[i64]) -> Vec<Vec<i64>> {
    if values.len() <= 1 {
        return vec![values.to_vec()];
    }
    let mut out = vec![];
    for i in 0..values.len() {
        let mut rest = values.to_vec();
        let head = rest.remove(i);
        for mut tail in permutations(&rest) {
            let mut row = vec![head];
            row.append(&mut tail);
            if !out.contains(&row) {
                out.push(row);
            }
        }
    }
    out
}

fn storyteller_costed(lines: &[String]) -> Vec<(String, i64)> {
    lines
        .iter()
        .map(|line| costed_paren(line).unwrap_or((line.clone(), 0)))
        .collect()
}

fn storyteller_backgrounds(profile: &Value, vampire: bool) -> Vec<String> {
    let names = storyteller_names(
        profile,
        "backgrounds",
        &[
            "Allies".into(),
            "Alternate Identity".into(),
            "Contacts".into(),
            "Domain".into(),
            "Fame".into(),
            "Generation".into(),
            "Herd".into(),
            "Influence".into(),
            "Mentor".into(),
            "Resources".into(),
            "Retainers".into(),
            "Status".into(),
        ],
    );
    if vampire {
        names
    } else {
        names
            .into_iter()
            .filter(|name| !["Domain", "Generation", "Herd"].contains(&name.as_str()))
            .collect()
    }
}

fn storyteller_attr_groups() -> Vec<(&'static str, &'static [&'static str])> {
    vec![
        ("Physical", &["Strength", "Dexterity", "Stamina"]),
        ("Social", &["Charisma", "Manipulation", "Appearance"]),
        ("Mental", &["Perception", "Intelligence", "Wits"]),
    ]
}

fn storyteller_ability_groups() -> Vec<(&'static str, &'static [&'static str])> {
    vec![
        (
            "Talents",
            &[
                "Alertness",
                "Athletics",
                "Awareness",
                "Brawl",
                "Empathy",
                "Expression",
                "Intimidation",
                "Leadership",
                "Streetwise",
                "Subterfuge",
            ],
        ),
        (
            "Skills",
            &[
                "Animal Ken",
                "Crafts",
                "Drive",
                "Etiquette",
                "Firearms",
                "Larceny",
                "Melee",
                "Performance",
                "Stealth",
                "Survival",
            ],
        ),
        (
            "Knowledges",
            &[
                "Academics",
                "Computer",
                "Finance",
                "Investigation",
                "Law",
                "Medicine",
                "Occult",
                "Politics",
                "Science",
                "Technology",
            ],
        ),
    ]
}

fn storyteller_attr_fallback() -> Vec<String> {
    storyteller_attr_groups()
        .into_iter()
        .flat_map(|row| row.1.iter().map(|name| (*name).to_string()))
        .collect()
}

fn storyteller_ability_fallback() -> Vec<String> {
    storyteller_ability_groups()
        .into_iter()
        .flat_map(|row| row.1.iter().map(|name| (*name).to_string()))
        .collect()
}

fn storyteller_clan_names() -> Vec<&'static str> {
    vec![
        "Assamite",
        "Brujah",
        "Followers of Set",
        "Gangrel",
        "Giovanni",
        "Lasombra",
        "Malkavian",
        "Nosferatu",
        "Ravnos",
        "Toreador",
        "Tremere",
        "Tzimisce",
        "Ventrue",
        "Caitiff",
    ]
}

fn storyteller_clan_disciplines(clan: &str) -> Vec<&'static str> {
    match clan {
        "Assamite" => vec!["Celerity", "Obfuscate", "Quietus"],
        "Brujah" => vec!["Celerity", "Potence", "Presence"],
        "Followers of Set" => vec!["Obfuscate", "Presence", "Serpentis"],
        "Gangrel" => vec!["Animalism", "Fortitude", "Protean"],
        "Giovanni" => vec!["Dominate", "Necromancy", "Potence"],
        "Lasombra" => vec!["Dominate", "Obtenebration", "Potence"],
        "Malkavian" => vec!["Auspex", "Dementation", "Obfuscate"],
        "Nosferatu" => vec!["Animalism", "Obfuscate", "Potence"],
        "Ravnos" => vec!["Animalism", "Chimerstry", "Fortitude"],
        "Toreador" => vec!["Auspex", "Celerity", "Presence"],
        "Tremere" => vec!["Auspex", "Dominate", "Thaumaturgy"],
        "Tzimisce" => vec!["Animalism", "Auspex", "Vicissitude"],
        "Ventrue" => vec!["Dominate", "Fortitude", "Presence"],
        _ => vec![],
    }
}

fn storyteller_all_disciplines() -> Vec<String> {
    let mut names: BTreeSet<String> = BTreeSet::new();
    for clan in storyteller_clan_names() {
        for name in storyteller_clan_disciplines(clan) {
            names.insert(name.to_string());
        }
    }
    names.into_iter().collect()
}

fn storyteller_archetypes() -> Vec<&'static str> {
    vec![
        "Architect",
        "Autocrat",
        "Bon Vivant",
        "Bravo",
        "Caregiver",
        "Celebrant",
        "Child",
        "Competitor",
        "Conformist",
        "Conniver",
        "Curmudgeon",
        "Deviant",
        "Director",
        "Fanatic",
        "Gallant",
        "Judge",
        "Loner",
        "Martyr",
        "Masochist",
        "Monster",
        "Pedagogue",
        "Penitent",
        "Perfectionist",
        "Rebel",
        "Rogue",
        "Survivor",
        "Thrill-Seeker",
        "Traditionalist",
        "Trickster",
        "Visionary",
    ]
}

struct D20Race {
    name: &'static str,
    adj: &'static [(&'static str, i64)],
    size: &'static str,
    speed: i64,
    skills: &'static [(&'static str, i64)],
    trait_text: &'static str,
}

struct D20Class {
    name: &'static str,
    hd: i64,
    bab: i64,
    good: &'static [&'static str],
    skill_pts: i64,
    armour: &'static str,
    skills: &'static [&'static str],
    features: &'static [&'static str],
}

fn d20_cost(score: i64) -> i64 {
    match score {
        8 => 0,
        9 => 1,
        10 => 2,
        11 => 3,
        12 => 4,
        13 => 5,
        14 => 6,
        15 => 8,
        16 => 10,
        17 => 13,
        18 => 16,
        _ => 99,
    }
}

fn d20_rank(category: &str) -> i64 {
    match category {
        "light" => 1,
        "medium" => 2,
        "heavy" => 3,
        _ => 0,
    }
}

fn check_d20(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "character");
    let rules = creation_rules(profile);
    let abilities = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
    let mut bought = ratings(&result.sheet, "point_buy");
    for name in abilities {
        bought.entry(name.to_string()).or_insert(10);
        if !(8..=18).contains(&bought[name]) {
            result.issue(format!(
                "{name} must be bought at 8–18 (it is {}).",
                bought[name]
            ));
        }
    }
    let mut stored_buy = BTreeMap::new();
    for name in abilities {
        stored_buy.insert(name.to_string(), bought[name]);
    }
    result
        .sheet
        .insert("point_buy".into(), map_i64(stored_buy.clone()));
    result.budget(
        "Ability points",
        abilities
            .iter()
            .map(|name| d20_cost(bought[*name]))
            .sum::<i64>() as f64,
        as_int(rules.get("point_buy"), 25) as f64,
        "point_buy",
    );
    let races = d20_races();
    let race_names: Vec<&str> = races.iter().map(|row| row.name).collect();
    let race_ok = check_choice(&mut result, "race", &race_names, "Race");
    let race = if race_ok {
        races
            .iter()
            .find(|row| row.name == sheet_str(&result.sheet, "race"))
            .unwrap_or(&races[0])
    } else {
        &races[0]
    };
    let classes = d20_classes();
    let class_names: Vec<&str> = classes.iter().map(|row| row.name).collect();
    let cls_ok = check_choice(&mut result, "class", &class_names, "Class");
    let cls_name = if cls_ok {
        sheet_str(&result.sheet, "class")
    } else {
        "Fighter".into()
    };
    let cls = classes
        .iter()
        .find(|row| row.name == cls_name)
        .unwrap_or_else(|| classes.iter().find(|row| row.name == "Fighter").unwrap());
    check_choice(
        &mut result,
        "alignment",
        &[
            "Lawful good",
            "Neutral good",
            "Chaotic good",
            "Lawful neutral",
            "True neutral",
            "Chaotic neutral",
            "Lawful evil",
            "Neutral evil",
            "Chaotic evil",
        ],
        "Alignment",
    );
    let alignment = sheet_str(&result.sheet, "alignment").to_lowercase();
    if cls.name == "Monk" && !alignment.contains("lawful") {
        result.issue("A monk must be lawful.");
    }
    if cls.name == "Paladin" && sheet_str(&result.sheet, "alignment") != "Lawful good" {
        result.issue("A paladin must be lawful good.");
    }
    if cls.name == "Barbarian" && alignment.contains("lawful") {
        result.issue("A barbarian cannot be lawful.");
    }
    let mut scores = BTreeMap::new();
    let mut mods = BTreeMap::new();
    for name in abilities {
        let value = bought[name]
            + race
                .adj
                .iter()
                .find(|row| row.0 == name)
                .map(|row| row.1)
                .unwrap_or(0);
        scores.insert(name.to_string(), value);
        mods.insert(name.to_string(), d20_mod(value));
    }
    result.sheet.insert("scores".into(), map_i64(scores));
    result
        .sheet
        .insert("abilities".into(), map_i64(mods.clone()));
    let small = race.size == "Small";
    let ranks = ratings(&result.sheet, "skill_ranks");
    let budget = (cls.skill_pts + mods["INT"]).max(1) * 4
        + if sheet_str(&result.sheet, "race") == "Human" {
            4
        } else {
            0
        };
    let mut spent = 0;
    let skills = d20_skills();
    for (name, rank) in &ranks {
        if !skills.iter().any(|row| row.0 == name) {
            result.issue(format!("{name} is not a 3.5 skill."));
            continue;
        }
        let own = cls.skills.contains(&name.as_str());
        let cap = if own { 4 } else { 2 };
        if !(0..=cap).contains(rank) {
            result.issue(format!(
                "{name}: {} skills max {cap} ranks at 1st level.",
                if own { "class" } else { "cross-class" }
            ));
        }
        spent += rank * if own { 1 } else { 2 };
    }
    result.budget("Skill points", spent as f64, budget as f64, "skill_ranks");
    result.sheet.insert(
        "skill_ranks".into(),
        map_i64(
            ranks
                .iter()
                .filter(|(_, v)| **v != 0)
                .map(|(k, v)| (k.clone(), *v))
                .collect(),
        ),
    );
    let mut armour_name = sheet_str(&result.sheet, "armour");
    if armour_name.is_empty() {
        armour_name = "None".into();
    }
    let mut shield_name = sheet_str(&result.sheet, "shield");
    if shield_name.is_empty() {
        shield_name = "None".into();
    }
    let armour_table = d20_armour();
    let shield_table = d20_shields();
    let mut armour = armour_table
        .iter()
        .find(|row| row.0 == armour_name)
        .copied();
    let mut shield = shield_table
        .iter()
        .find(|row| row.0 == shield_name)
        .copied();
    if armour.is_none() {
        result.issue(format!("{armour_name} is not armour in these rules."));
        armour = armour_table.iter().find(|row| row.0 == "None").copied();
    }
    if shield.is_none() {
        result.issue(format!("{shield_name} is not a shield in these rules."));
        shield = shield_table.iter().find(|row| row.0 == "None").copied();
    }
    let armour = armour.unwrap();
    let shield = shield.unwrap();
    if d20_rank(armour.4) > d20_rank(cls.armour) {
        result.issue(format!(
            "A {} is not proficient with {} armour.",
            cls.name.to_lowercase(),
            armour.4
        ));
    }
    if cls.name == "Druid"
        && ["Chain shirt", "Scale mail", "Chainmail", "Breastplate"].contains(&armour_name.as_str())
    {
        result.issue("Druids will not wear metal armour.");
    }
    if shield_name != "None" && ["Monk", "Sorcerer", "Wizard"].contains(&cls.name) {
        result.issue(format!(
            "A {} is not proficient with shields.",
            cls.name.to_lowercase()
        ));
    }
    if shield_name == "Tower shield" && cls.name != "Fighter" {
        result.issue("Only fighters are proficient with tower shields.");
    }
    let acp = armour.3 + shield.2;
    let trained_only = [
        "Decipher Script",
        "Disable Device",
        "Handle Animal",
        "Open Lock",
        "Profession",
        "Sleight of Hand",
        "Spellcraft",
        "Tumble",
        "Use Magic Device",
    ];
    let armour_check = [
        "Balance",
        "Climb",
        "Escape Artist",
        "Hide",
        "Jump",
        "Move Silently",
        "Sleight of Hand",
        "Tumble",
    ];
    let mut totals = BTreeMap::new();
    for (name, ability) in skills {
        let rank = ranks.get(*name).copied().unwrap_or(0);
        if rank == 0 && (trained_only.contains(name) || name.starts_with("Knowledge")) {
            continue;
        }
        let mut total = rank
            + mods[*ability]
            + race
                .skills
                .iter()
                .find(|row| row.0 == *name)
                .map(|row| row.1)
                .unwrap_or(0);
        if armour_check.contains(name) {
            total += acp;
        }
        if *name == "Swim" {
            total += acp * 2;
        }
        if *name == "Hide" && small {
            total += 4;
        }
        totals.insert((*name).to_string(), total);
    }
    let feats = text_list(&result.sheet, "feats");
    let allowed = 1
        + i64::from(sheet_str(&result.sheet, "race") == "Human")
        + i64::from(cls.name == "Fighter");
    let mut auto = vec![];
    if cls.name == "Wizard" {
        auto.push("Scribe Scroll".to_string());
    }
    if cls.name == "Ranger" {
        auto.push("Track".to_string());
    }
    if cls.name == "Monk" {
        auto.push("Improved Unarmed Strike".to_string());
    }
    let chosen: Vec<String> = feats
        .iter()
        .filter(|name| !auto.iter().any(|row| row == *name))
        .cloned()
        .collect();
    let feat_list = d20_feats();
    for feat in &chosen {
        let base = feat.split(" (").next().unwrap_or(feat);
        if !feat_list.contains(&base) {
            result.issue(format!("{feat} is not a 3.5 feat on this list."));
        }
    }
    if chosen.len() as i64 != allowed {
        result.issue(format!(
            "Choose {allowed} feat{} ({} chosen).",
            if allowed > 1 { "s" } else { "" },
            chosen.len()
        ));
    }
    let fighter_feats = [
        "Blind-Fight",
        "Combat Expertise",
        "Combat Reflexes",
        "Dodge",
        "Improved Initiative",
        "Improved Unarmed Strike",
        "Mounted Combat",
        "Point Blank Shot",
        "Power Attack",
        "Precise Shot",
        "Quick Draw",
        "Two-Weapon Fighting",
        "Weapon Finesse",
        "Weapon Focus",
    ];
    if cls.name == "Fighter"
        && !chosen
            .iter()
            .any(|feat| fighter_feats.contains(&feat.split(" (").next().unwrap_or(feat)))
    {
        result.issue("A fighter's bonus feat must be a fighter feat.");
    }
    if chosen.iter().any(|feat| feat == "Weapon Finesse") && cls.bab < 1 {
        result.issue("Weapon Finesse needs base attack +1.");
    }
    if chosen.iter().any(|feat| feat == "Precise Shot")
        && !chosen.iter().any(|feat| feat == "Point Blank Shot")
    {
        result.issue("Precise Shot needs Point Blank Shot.");
    }
    if chosen.iter().any(|feat| feat == "Spell Focus")
        && !["Bard", "Cleric", "Druid", "Sorcerer", "Wizard"].contains(&cls.name)
    {
        result.issue("Spell Focus needs the ability to cast spells.");
    }
    let mut all_feats = auto;
    all_feats.extend(chosen);
    result
        .sheet
        .insert("feats".into(), strings_json(&all_feats));
    let feat_skills = [
        ("Alertness", ["Listen", "Spot"]),
        ("Stealthy", ["Hide", "Move Silently"]),
        ("Negotiator", ["Diplomacy", "Sense Motive"]),
        ("Persuasive", ["Bluff", "Intimidate"]),
        ("Investigator", ["Gather Information", "Search"]),
        ("Athletic", ["Climb", "Swim"]),
        ("Acrobatic", ["Jump", "Tumble"]),
        ("Agile", ["Balance", "Escape Artist"]),
        ("Deft Hands", ["Sleight of Hand", "Use Rope"]),
        ("Diligent", ["Appraise", "Decipher Script"]),
        ("Self-Sufficient", ["Heal", "Survival"]),
        ("Deceitful", ["Disguise", "Forgery"]),
        ("Magical Aptitude", ["Spellcraft", "Use Magic Device"]),
        ("Animal Affinity", ["Handle Animal", "Ride"]),
        ("Nimble Fingers", ["Disable Device", "Open Lock"]),
    ];
    for (feat, names) in feat_skills {
        if all_feats.iter().any(|row| row == feat) {
            for name in names {
                if let Some(total) = totals.get_mut(name) {
                    *total += 2;
                }
            }
        }
    }
    let mut saves = BTreeMap::new();
    saves.insert(
        "Fortitude".into(),
        i64::from(cls.good.contains(&"Fortitude")) * 2 + mods["CON"],
    );
    saves.insert(
        "Reflex".into(),
        i64::from(cls.good.contains(&"Reflex")) * 2 + mods["DEX"],
    );
    saves.insert(
        "Will".into(),
        i64::from(cls.good.contains(&"Will")) * 2 + mods["WIS"],
    );
    if sheet_str(&result.sheet, "race") == "Halfling" {
        for value in saves.values_mut() {
            *value += 1;
        }
    }
    for (feat, save) in [
        ("Great Fortitude", "Fortitude"),
        ("Lightning Reflexes", "Reflex"),
        ("Iron Will", "Will"),
    ] {
        if all_feats.iter().any(|row| row == feat) {
            *saves.get_mut(save).unwrap() += 2;
        }
    }
    result.sheet.insert("saves".into(), map_i64(saves.clone()));
    for (name, value) in &saves {
        totals.insert(name.clone(), *value);
    }
    if cls.name == "Cleric" {
        let domains = text_list(&result.sheet, "domains");
        let known = d20_domains();
        if domains.len() != 2 || domains.iter().any(|name| !known.contains(&name.as_str())) {
            result.issue("A cleric chooses two domains.");
        }
        result
            .sheet
            .insert("domains".into(), strings_json(&domains));
    }
    let hp = (cls.hd
        + mods["CON"]
        + if all_feats.iter().any(|row| row == "Toughness") {
            3
        } else {
            0
        })
    .max(1);
    result.sheet.insert("hp".into(), json!(hp));
    result.sheet.insert("max_hp".into(), json!(hp));
    let dex_ac = mods["DEX"].min(armour.2);
    let mut ac = 10 + armour.1 + shield.1 + dex_ac + i64::from(small);
    if cls.name == "Monk" && armour_name == "None" && shield_name == "None" {
        ac += mods["WIS"].max(0);
    }
    if all_feats.iter().any(|row| row == "Dodge") {
        ac += 1;
    }
    result.sheet.insert("ac".into(), json!(ac));
    result.sheet.insert("bab".into(), json!(cls.bab));
    result.sheet.insert(
        "initiative".into(),
        json!(
            mods["DEX"]
                + if all_feats.iter().any(|row| row == "Improved Initiative") {
                    4
                } else {
                    0
                }
        ),
    );
    let speed = race.speed
        + if cls.name == "Barbarian" && d20_rank(armour.4) < 3 {
            10
        } else {
            0
        };
    result
        .sheet
        .insert("speed".into(), json!(format!("{speed} ft")));
    let weapons = d20_weapons();
    let mut weapon = sheet_str(&result.sheet, "weapon");
    if !weapons.iter().any(|row| row.0 == weapon) {
        result.issue("Choose a weapon.");
        weapon = "Unarmed strike".into();
    }
    let weapon_row = weapons.iter().find(|row| row.0 == weapon).unwrap();
    let mut die = weapon_row.1.to_string();
    if cls.name == "Monk" && weapon == "Unarmed strike" {
        die = "1d6".into();
    }
    let finesse = all_feats.iter().any(|row| row == "Weapon Finesse")
        && ["Dagger", "Rapier", "Short sword", "Unarmed strike"].contains(&weapon.as_str());
    let attack_mod = if weapon_row.3 == "ranged" || finesse {
        mods["DEX"]
    } else {
        mods["STR"]
    };
    let focus = i64::from(all_feats.iter().any(|row| row.starts_with("Weapon Focus")));
    let to_hit = cls.bab + attack_mod + i64::from(small) + focus;
    result.sheet.insert("to_hit".into(), json!(to_hit));
    let dmg = if weapon_row.3 == "melee" || weapon == "Sling" {
        mods["STR"]
    } else {
        0
    };
    if small {
        die = match die.as_str() {
            "1d3" => "1d2".into(),
            "1d4" => "1d3".into(),
            "1d6" => "1d4".into(),
            "1d8" => "1d6".into(),
            "1d12" => "1d10".into(),
            "2d6" => "1d10".into(),
            other => other.to_string(),
        };
    }
    let damage = if dmg != 0 {
        format!("{die}{dmg:+}")
    } else {
        die
    };
    result.sheet.insert("damage".into(), json!(damage.clone()));
    result.sheet.insert(
        "weapons".into(),
        json!([{"name": weapon, "attack": format!("{to_hit:+}"), "damage": damage, "critical": weapon_row.2}]),
    );
    totals.insert(weapon, to_hit);
    result.sheet.insert("skills".into(), map_i64(totals));
    let mut features: Vec<String> = cls.features.iter().map(|row| (*row).to_string()).collect();
    features.push(race.trait_text.to_string());
    result
        .sheet
        .insert("features".into(), strings_json(&features));
    result.sheet.insert("level".into(), json!(1));
    result.sheet.insert(
        "species".into(),
        result.sheet.get("race").cloned().unwrap_or(Value::Null),
    );
    let mut languages = text_list(&result.sheet, "languages");
    if languages.is_empty() {
        languages.push("Common".into());
    }
    result
        .sheet
        .insert("languages".into(), strings_json(&languages));
    let spells = text_list(&result.sheet, "spells");
    if ["Wizard", "Sorcerer", "Cleric", "Druid", "Bard"].contains(&cls.name) && spells.is_empty() {
        result.issue(format!(
            "List the {}'s starting spells.",
            cls.name.to_lowercase()
        ));
    }
    result.sheet.insert("spells".into(), strings_json(&spells));
    let gear = text_list(&result.sheet, "gear");
    result.sheet.insert("gear".into(), strings_json(&gear));
    result
}

fn d20_feats() -> &'static [&'static str] {
    &[
        "Acrobatic",
        "Agile",
        "Alertness",
        "Animal Affinity",
        "Athletic",
        "Blind-Fight",
        "Brew Potion",
        "Combat Casting",
        "Combat Expertise",
        "Combat Reflexes",
        "Deceitful",
        "Deft Hands",
        "Diligent",
        "Dodge",
        "Endurance",
        "Eschew Materials",
        "Extra Turning",
        "Great Fortitude",
        "Improved Initiative",
        "Improved Unarmed Strike",
        "Investigator",
        "Iron Will",
        "Lightning Reflexes",
        "Magical Aptitude",
        "Martial Weapon Proficiency",
        "Mounted Combat",
        "Negotiator",
        "Nimble Fingers",
        "Persuasive",
        "Point Blank Shot",
        "Power Attack",
        "Precise Shot",
        "Quick Draw",
        "Run",
        "Self-Sufficient",
        "Skill Focus",
        "Spell Focus",
        "Spell Penetration",
        "Stealthy",
        "Toughness",
        "Track",
        "Two-Weapon Fighting",
        "Weapon Finesse",
        "Weapon Focus",
    ]
}

fn d20_domains() -> &'static [&'static str] {
    &[
        "Air",
        "Animal",
        "Chaos",
        "Death",
        "Destruction",
        "Earth",
        "Evil",
        "Fire",
        "Good",
        "Healing",
        "Knowledge",
        "Law",
        "Luck",
        "Magic",
        "Plant",
        "Protection",
        "Strength",
        "Sun",
        "Travel",
        "Trickery",
        "War",
        "Water",
    ]
}

fn d20_races() -> Vec<D20Race> {
    vec![
        D20Race {
            name: "Human",
            adj: &[],
            size: "Medium",
            speed: 30,
            skills: &[],
            trait_text: "Bonus feat; 4 extra skill points at 1st level.",
        },
        D20Race {
            name: "Dwarf",
            adj: &[("CON", 2), ("CHA", -2)],
            size: "Medium",
            speed: 20,
            skills: &[],
            trait_text: "Darkvision 60 ft; stonecunning; +2 saves vs poison and spells.",
        },
        D20Race {
            name: "Elf",
            adj: &[("DEX", 2), ("CON", -2)],
            size: "Medium",
            speed: 30,
            skills: &[("Listen", 2), ("Search", 2), ("Spot", 2)],
            trait_text: "Low-light vision; immune to sleep; +2 saves vs enchantment.",
        },
        D20Race {
            name: "Gnome",
            adj: &[("CON", 2), ("STR", -2)],
            size: "Small",
            speed: 20,
            skills: &[("Listen", 2)],
            trait_text: "Low-light vision; +2 saves vs illusions.",
        },
        D20Race {
            name: "Half-elf",
            adj: &[],
            size: "Medium",
            speed: 30,
            skills: &[
                ("Listen", 1),
                ("Search", 1),
                ("Spot", 1),
                ("Diplomacy", 2),
                ("Gather Information", 2),
            ],
            trait_text: "Low-light vision; immune to sleep; elven blood.",
        },
        D20Race {
            name: "Half-orc",
            adj: &[("STR", 2), ("INT", -2), ("CHA", -2)],
            size: "Medium",
            speed: 30,
            skills: &[],
            trait_text: "Darkvision 60 ft; orc blood.",
        },
        D20Race {
            name: "Halfling",
            adj: &[("DEX", 2), ("STR", -2)],
            size: "Small",
            speed: 20,
            skills: &[
                ("Climb", 2),
                ("Jump", 2),
                ("Listen", 2),
                ("Move Silently", 2),
            ],
            trait_text: "+1 all saves; +1 thrown weapons; +2 vs fear.",
        },
    ]
}

fn d20_skills() -> &'static [(&'static str, &'static str)] {
    &[
        ("Appraise", "INT"),
        ("Balance", "DEX"),
        ("Bluff", "CHA"),
        ("Climb", "STR"),
        ("Concentration", "CON"),
        ("Craft", "INT"),
        ("Decipher Script", "INT"),
        ("Diplomacy", "CHA"),
        ("Disable Device", "INT"),
        ("Disguise", "CHA"),
        ("Escape Artist", "DEX"),
        ("Forgery", "INT"),
        ("Gather Information", "CHA"),
        ("Handle Animal", "CHA"),
        ("Heal", "WIS"),
        ("Hide", "DEX"),
        ("Intimidate", "CHA"),
        ("Jump", "STR"),
        ("Knowledge (arcana)", "INT"),
        ("Knowledge (dungeoneering)", "INT"),
        ("Knowledge (geography)", "INT"),
        ("Knowledge (history)", "INT"),
        ("Knowledge (local)", "INT"),
        ("Knowledge (nature)", "INT"),
        ("Knowledge (nobility and royalty)", "INT"),
        ("Knowledge (religion)", "INT"),
        ("Knowledge (the planes)", "INT"),
        ("Listen", "WIS"),
        ("Move Silently", "DEX"),
        ("Open Lock", "DEX"),
        ("Perform", "CHA"),
        ("Profession", "WIS"),
        ("Ride", "DEX"),
        ("Search", "INT"),
        ("Sense Motive", "WIS"),
        ("Sleight of Hand", "DEX"),
        ("Spellcraft", "INT"),
        ("Spot", "WIS"),
        ("Survival", "WIS"),
        ("Swim", "STR"),
        ("Tumble", "DEX"),
        ("Use Magic Device", "CHA"),
        ("Use Rope", "DEX"),
    ]
}

fn d20_classes() -> Vec<D20Class> {
    vec![
        D20Class {
            name: "Barbarian",
            hd: 12,
            bab: 1,
            good: &["Fortitude"],
            skill_pts: 4,
            armour: "medium",
            skills: &[
                "Climb",
                "Craft",
                "Handle Animal",
                "Intimidate",
                "Jump",
                "Listen",
                "Ride",
                "Survival",
                "Swim",
            ],
            features: &["Fast movement (+10 ft)", "Illiteracy", "Rage 1/day"],
        },
        D20Class {
            name: "Bard",
            hd: 6,
            bab: 0,
            good: &["Reflex", "Will"],
            skill_pts: 6,
            armour: "light",
            skills: &[
                "Appraise",
                "Balance",
                "Bluff",
                "Climb",
                "Concentration",
                "Craft",
                "Decipher Script",
                "Diplomacy",
                "Disguise",
                "Escape Artist",
                "Gather Information",
                "Hide",
                "Jump",
                "Knowledge (arcana)",
                "Knowledge (dungeoneering)",
                "Knowledge (geography)",
                "Knowledge (history)",
                "Knowledge (local)",
                "Knowledge (nature)",
                "Knowledge (nobility and royalty)",
                "Knowledge (religion)",
                "Knowledge (the planes)",
                "Listen",
                "Move Silently",
                "Perform",
                "Profession",
                "Sense Motive",
                "Sleight of Hand",
                "Spellcraft",
                "Swim",
                "Tumble",
                "Use Magic Device",
            ],
            features: &[
                "Bardic music",
                "Bardic knowledge",
                "Countersong",
                "Fascinate",
                "Inspire courage +1",
                "Spells (CHA)",
            ],
        },
        D20Class {
            name: "Cleric",
            hd: 8,
            bab: 0,
            good: &["Fortitude", "Will"],
            skill_pts: 2,
            armour: "heavy",
            skills: &[
                "Concentration",
                "Craft",
                "Diplomacy",
                "Heal",
                "Knowledge (arcana)",
                "Knowledge (history)",
                "Knowledge (religion)",
                "Knowledge (the planes)",
                "Profession",
                "Spellcraft",
            ],
            features: &[
                "Aura",
                "Spells (WIS)",
                "Two domains",
                "Turn or rebuke undead",
                "Spontaneous casting",
            ],
        },
        D20Class {
            name: "Druid",
            hd: 8,
            bab: 0,
            good: &["Fortitude", "Will"],
            skill_pts: 4,
            armour: "medium",
            skills: &[
                "Concentration",
                "Craft",
                "Diplomacy",
                "Handle Animal",
                "Heal",
                "Knowledge (nature)",
                "Listen",
                "Profession",
                "Ride",
                "Spellcraft",
                "Spot",
                "Survival",
                "Swim",
            ],
            features: &[
                "Animal companion",
                "Nature sense",
                "Wild empathy",
                "Spells (WIS)",
                "No metal armour",
            ],
        },
        D20Class {
            name: "Fighter",
            hd: 10,
            bab: 1,
            good: &["Fortitude"],
            skill_pts: 2,
            armour: "heavy",
            skills: &[
                "Climb",
                "Craft",
                "Handle Animal",
                "Intimidate",
                "Jump",
                "Ride",
                "Swim",
            ],
            features: &["Bonus fighter feat"],
        },
        D20Class {
            name: "Monk",
            hd: 8,
            bab: 0,
            good: &["Fortitude", "Reflex", "Will"],
            skill_pts: 4,
            armour: "none",
            skills: &[
                "Balance",
                "Climb",
                "Concentration",
                "Craft",
                "Diplomacy",
                "Escape Artist",
                "Hide",
                "Jump",
                "Knowledge (arcana)",
                "Knowledge (religion)",
                "Listen",
                "Move Silently",
                "Perform",
                "Profession",
                "Sense Motive",
                "Spot",
                "Swim",
                "Tumble",
            ],
            features: &[
                "AC bonus (WIS)",
                "Flurry of blows",
                "Unarmed strike 1d6",
                "Bonus feat",
            ],
        },
        D20Class {
            name: "Paladin",
            hd: 10,
            bab: 1,
            good: &["Fortitude"],
            skill_pts: 2,
            armour: "heavy",
            skills: &[
                "Concentration",
                "Craft",
                "Diplomacy",
                "Handle Animal",
                "Heal",
                "Knowledge (nobility and royalty)",
                "Knowledge (religion)",
                "Profession",
                "Ride",
                "Sense Motive",
            ],
            features: &["Aura of good", "Detect evil", "Smite evil 1/day"],
        },
        D20Class {
            name: "Ranger",
            hd: 8,
            bab: 1,
            good: &["Fortitude", "Reflex"],
            skill_pts: 6,
            armour: "light",
            skills: &[
                "Climb",
                "Concentration",
                "Craft",
                "Handle Animal",
                "Heal",
                "Hide",
                "Jump",
                "Knowledge (dungeoneering)",
                "Knowledge (geography)",
                "Knowledge (nature)",
                "Listen",
                "Move Silently",
                "Profession",
                "Ride",
                "Search",
                "Spot",
                "Survival",
                "Swim",
                "Use Rope",
            ],
            features: &["1st favoured enemy", "Track", "Wild empathy"],
        },
        D20Class {
            name: "Rogue",
            hd: 6,
            bab: 0,
            good: &["Reflex"],
            skill_pts: 8,
            armour: "light",
            skills: &[
                "Appraise",
                "Balance",
                "Bluff",
                "Climb",
                "Craft",
                "Decipher Script",
                "Diplomacy",
                "Disable Device",
                "Disguise",
                "Escape Artist",
                "Forgery",
                "Gather Information",
                "Hide",
                "Intimidate",
                "Jump",
                "Knowledge (local)",
                "Listen",
                "Move Silently",
                "Open Lock",
                "Perform",
                "Profession",
                "Search",
                "Sense Motive",
                "Sleight of Hand",
                "Spot",
                "Swim",
                "Tumble",
                "Use Magic Device",
                "Use Rope",
            ],
            features: &["Sneak attack +1d6", "Trapfinding"],
        },
        D20Class {
            name: "Sorcerer",
            hd: 4,
            bab: 0,
            good: &["Will"],
            skill_pts: 2,
            armour: "none",
            skills: &[
                "Bluff",
                "Concentration",
                "Craft",
                "Knowledge (arcana)",
                "Profession",
                "Spellcraft",
            ],
            features: &[
                "Summon familiar",
                "Spells (CHA): 4 cantrips, 2 first-level known",
            ],
        },
        D20Class {
            name: "Wizard",
            hd: 4,
            bab: 0,
            good: &["Will"],
            skill_pts: 2,
            armour: "none",
            skills: &[
                "Concentration",
                "Craft",
                "Decipher Script",
                "Knowledge (arcana)",
                "Knowledge (dungeoneering)",
                "Knowledge (geography)",
                "Knowledge (history)",
                "Knowledge (local)",
                "Knowledge (nature)",
                "Knowledge (nobility and royalty)",
                "Knowledge (religion)",
                "Knowledge (the planes)",
                "Profession",
                "Spellcraft",
            ],
            features: &[
                "Scribe Scroll",
                "Summon familiar",
                "Spellbook: all cantrips + 3 + INT first-level spells",
            ],
        },
    ]
}

fn d20_armour() -> &'static [(&'static str, i64, i64, i64, &'static str)] {
    &[
        ("None", 0, 99, 0, "none"),
        ("Padded", 1, 8, 0, "light"),
        ("Leather", 2, 6, 0, "light"),
        ("Studded leather", 3, 5, -1, "light"),
        ("Chain shirt", 4, 4, -2, "light"),
        ("Hide", 3, 4, -3, "medium"),
        ("Scale mail", 4, 3, -4, "medium"),
        ("Chainmail", 5, 2, -5, "medium"),
        ("Breastplate", 5, 3, -4, "medium"),
        ("Banded mail", 6, 1, -6, "heavy"),
        ("Half-plate", 7, 0, -7, "heavy"),
        ("Full plate", 8, 1, -6, "heavy"),
    ]
}

fn d20_shields() -> &'static [(&'static str, i64, i64)] {
    &[
        ("None", 0, 0),
        ("Buckler", 1, -1),
        ("Light shield", 1, -1),
        ("Heavy shield", 2, -2),
        ("Tower shield", 4, -10),
    ]
}

fn d20_weapons() -> &'static [(&'static str, &'static str, &'static str, &'static str)] {
    &[
        ("Unarmed strike", "1d3", "×2", "melee"),
        ("Dagger", "1d4", "19–20/×2", "melee"),
        ("Club", "1d6", "×2", "melee"),
        ("Quarterstaff", "1d6", "×2", "melee"),
        ("Mace, heavy", "1d8", "×2", "melee"),
        ("Morningstar", "1d8", "×2", "melee"),
        ("Shortspear", "1d6", "×2", "melee"),
        ("Rapier", "1d6", "18–20/×2", "melee"),
        ("Short sword", "1d6", "19–20/×2", "melee"),
        ("Longsword", "1d8", "19–20/×2", "melee"),
        ("Battleaxe", "1d8", "×3", "melee"),
        ("Greataxe", "1d12", "×3", "melee"),
        ("Greatsword", "2d6", "19–20/×2", "melee"),
        ("Scimitar", "1d6", "18–20/×2", "melee"),
        ("Warhammer", "1d8", "×3", "melee"),
        ("Light crossbow", "1d8", "19–20/×2", "ranged"),
        ("Shortbow", "1d6", "×3", "ranged"),
        ("Longbow", "1d8", "×3", "ranged"),
        ("Sling", "1d4", "×2", "ranged"),
        ("Javelin", "1d6", "×2", "ranged"),
    ]
}

fn fourth_cost(score: i64) -> i64 {
    match score {
        8 => 0,
        9 => 1,
        10 => 2,
        11 => 3,
        12 => 4,
        13 => 5,
        14 => 7,
        15 => 9,
        16 => 11,
        17 => 14,
        18 => 18,
        _ => 99,
    }
}

fn check_fourth(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "character");
    let abilities = ["STR", "CON", "DEX", "INT", "WIS", "CHA"];
    let mut bought = ratings(&result.sheet, "point_buy");
    for name in abilities {
        bought.entry(name.to_string()).or_insert(10);
        if !(8..=18).contains(&bought[name]) {
            result.issue(format!(
                "{name} must be bought at 8–18 (it is {}).",
                bought[name]
            ));
        }
    }
    if bought.values().filter(|value| **value < 10).count() > 1 {
        result.issue("Only one ability may start below 10.");
    }
    let mut stored_buy = BTreeMap::new();
    for name in abilities {
        stored_buy.insert(name.to_string(), bought[name]);
    }
    result.sheet.insert("point_buy".into(), map_i64(stored_buy));
    result.budget(
        "Ability points",
        abilities
            .iter()
            .map(|name| fourth_cost(bought[*name]))
            .sum::<i64>() as f64,
        (as_int(creation_rules(profile).get("point_buy"), 22) + 10) as f64,
        "point_buy",
    );
    let races = fourth_races();
    let race_names: Vec<&str> = races.iter().map(|row| row.0).collect();
    let race_name = sheet_str(&result.sheet, "race");
    let race = if check_choice(&mut result, "race", &race_names, "Race") {
        races
            .iter()
            .find(|row| row.0 == race_name)
            .unwrap_or(&races[6])
    } else {
        &races[6]
    };
    let classes = fourth_classes();
    let class_names: Vec<&str> = classes.iter().map(|row| row.0).collect();
    let mut cls_name = sheet_str(&result.sheet, "class");
    let cls = if check_choice(&mut result, "class", &class_names, "Class") {
        classes.iter().find(|row| row.0 == cls_name)
    } else {
        None
    };
    let cls = if let Some(cls) = cls {
        cls
    } else {
        cls_name = "Fighter".into();
        classes.iter().find(|row| row.0 == "Fighter").unwrap()
    };
    let human = race_name == "Human";
    let mut scores = bought.clone();
    for name in race.1 {
        *scores.entry((*name).to_string()).or_insert(10) += 2;
    }
    if human {
        let pick = sheet_str(&result.sheet, "human_bonus");
        if !abilities.contains(&pick.as_str()) {
            result.issue("A human adds +2 to one ability.");
        } else {
            *scores.entry(pick).or_insert(10) += 2;
        }
    }
    let mut mods = BTreeMap::new();
    for name in abilities {
        mods.insert(name.to_string(), d20_mod(scores[name]));
    }
    result
        .sheet
        .insert("scores".into(), map_i64(scores.clone()));
    result
        .sheet
        .insert("abilities".into(), map_i64(mods.clone()));
    let trained = text_list(&result.sheet, "trained");
    for req in &cls.4 {
        if !req
            .split('|')
            .any(|part| trained.iter().any(|row| row == part))
        {
            result.issue(format!(
                "A {} is trained in {}.",
                cls_name.to_lowercase(),
                req.split('|').collect::<Vec<_>>().join(" or ")
            ));
        }
    }
    let expected =
        cls.4.len() as i64 + cls.6 + i64::from(human) + i64::from(race_name == "Eladrin");
    let skills = catalogues::creation_fourth_skills();
    for skill in &trained {
        if catalogues::creation_fourth_skill(skill).is_none() {
            result.issue(format!("{skill} is not a 4e skill."));
        } else if !cls.5.contains(&skill.as_str())
            && !cls
                .4
                .iter()
                .any(|req| req.split('|').any(|part| part == skill))
            && !(human || race_name == "Eladrin")
        {
            result.issue(format!(
                "{skill} is not on the {} skill list.",
                cls_name.to_lowercase()
            ));
        }
    }
    let unique: BTreeSet<_> = trained.iter().cloned().collect();
    if unique.len() as i64 != expected {
        result.issue(format!(
            "Train {expected} skills ({} chosen).",
            unique.len()
        ));
    }
    result
        .sheet
        .insert("trained".into(), strings_json(&trained));
    let armour_table = [
        ("Cloth", 0, 0, 0, false),
        ("Leather", 2, 0, 0, false),
        ("Hide", 3, -1, 0, false),
        ("Chainmail", 6, -1, -1, true),
        ("Scale", 7, 0, -1, true),
        ("Plate", 8, -2, -1, true),
    ];
    let mut armour_name = sheet_str(&result.sheet, "armour");
    if armour_name.is_empty() {
        armour_name = "Cloth".into();
    }
    let mut armour = armour_table
        .iter()
        .find(|row| row.0 == armour_name)
        .copied();
    if armour.is_none() {
        result.issue(format!("{armour_name} is not armour in these rules."));
        armour_name = "Cloth".into();
        armour = armour_table.iter().find(|row| row.0 == "Cloth").copied();
    }
    let armour = armour.unwrap();
    let order: Vec<&str> = armour_table.iter().map(|row| row.0).collect();
    if order
        .iter()
        .position(|name| *name == armour_name)
        .unwrap_or(0)
        > order.iter().position(|name| *name == cls.7).unwrap_or(0)
    {
        result.issue(format!(
            "A {} is trained in armour up to {}.",
            cls_name.to_lowercase(),
            cls.7.to_lowercase()
        ));
    }
    let mut shield_name = sheet_str(&result.sheet, "shield");
    if shield_name.is_empty() {
        shield_name = "None".into();
    }
    let shields = [("None", 0, 0), ("Light", 1, 0), ("Heavy", 2, -2)];
    let shield = shields
        .iter()
        .find(|row| row.0 == shield_name)
        .copied()
        .unwrap_or(shields[0]);
    if shield_name != "None"
        && (cls.8.is_none() || (shield_name == "Heavy" && cls.8 != Some("Heavy")))
    {
        result.issue(format!(
            "A {} is not trained with {} shields.",
            cls_name.to_lowercase(),
            shield_name.to_lowercase()
        ));
    }
    let penalty = armour.2 + shield.2;
    let armour_penalty = [
        "Acrobatics",
        "Athletics",
        "Endurance",
        "Stealth",
        "Thievery",
    ];
    let mut totals = BTreeMap::new();
    for name in skills {
        let ability = catalogues::creation_fourth_skill(name).unwrap();
        totals.insert(
            (*name).to_string(),
            mods[ability]
                + if trained.iter().any(|row| row == name) {
                    5
                } else {
                    0
                }
                + race
                    .3
                    .iter()
                    .find(|row| row.0 == *name)
                    .map(|row| row.1)
                    .unwrap_or(0)
                + if armour_penalty.contains(name) {
                    penalty
                } else {
                    0
                },
        );
    }
    let human_def = i64::from(human);
    let ac_ability = if armour.4 {
        0
    } else {
        mods["DEX"].max(mods["INT"])
    };
    let def_bonus = |name: &str| {
        cls.3
            .iter()
            .find(|row| row.0 == name)
            .map(|row| row.1)
            .unwrap_or(0)
    };
    let defences = json!({
        "AC": 10 + armour.1 + shield.1 + ac_ability,
        "Fortitude": 10 + mods["STR"].max(mods["CON"]) + def_bonus("Fortitude") + human_def,
        "Reflex": 10 + mods["DEX"].max(mods["INT"]) + def_bonus("Reflex") + shield.1 + human_def,
        "Will": 10 + mods["WIS"].max(mods["CHA"]) + def_bonus("Will") + human_def,
    });
    result.sheet.insert("defences".into(), defences.clone());
    result.sheet.insert("ac".into(), defences["AC"].clone());
    totals.insert("Fortitude".into(), defences["Fortitude"].as_i64().unwrap());
    totals.insert("Reflex".into(), defences["Reflex"].as_i64().unwrap());
    totals.insert("Will".into(), defences["Will"].as_i64().unwrap());
    let feats = text_list(&result.sheet, "feats");
    let hp = cls.1
        + scores["CON"]
        + if feats.iter().any(|row| row == "Toughness") {
            5
        } else {
            0
        };
    result.sheet.insert("hp".into(), json!(hp));
    result.sheet.insert("max_hp".into(), json!(hp));
    result.sheet.insert("bloodied".into(), json!(hp / 2));
    result.sheet.insert("surge_value".into(), json!(hp / 4));
    let surges = cls.2 + mods["CON"];
    result.sheet.insert("surges".into(), json!(surges));
    result.sheet.insert("max_surges".into(), json!(surges));
    result.sheet.insert("initiative".into(), json!(mods["DEX"]));
    result
        .sheet
        .insert("speed".into(), json!(race.2 + armour.3));
    let at_will = text_list(&result.sheet, "at_will");
    let encounter = text_list(&result.sheet, "encounter");
    let daily = text_list(&result.sheet, "daily");
    let want_at_will = if human { 3 } else { 2 };
    if at_will.len() != want_at_will {
        result.issue(format!("Choose {want_at_will} at-will attack powers."));
    }
    if encounter.len() != 1 {
        result.issue("Choose one encounter attack power.");
    }
    if daily.len() != 1 {
        result.issue("Choose one daily attack power.");
    }
    result
        .sheet
        .insert("at_will".into(), strings_json(&at_will));
    result
        .sheet
        .insert("encounter".into(), strings_json(&encounter));
    result.sheet.insert("daily".into(), strings_json(&daily));
    let mut powers = vec![];
    powers.extend(at_will.iter().map(|row| format!("At-will: {row}")));
    powers.extend(encounter.iter().map(|row| format!("Encounter: {row}")));
    powers.extend(daily.iter().map(|row| format!("Daily: {row}")));
    result.sheet.insert("powers".into(), strings_json(&powers));
    if feats.len() != if human { 2 } else { 1 } {
        result.issue(format!(
            "Choose {} feat{}.",
            if human { 2 } else { 1 },
            if human { "s" } else { "" }
        ));
    }
    result.sheet.insert("feats".into(), strings_json(&feats));
    let mut ability = sheet_str(&result.sheet, "weapon_ability");
    if !abilities.contains(&ability.as_str()) {
        ability = "STR".into();
    }
    let weapon = sheet_str(&result.sheet, "weapon").trim().to_string();
    if weapon.is_empty() {
        result.issue("Name a weapon or implement.");
    }
    let prof = as_int(result.sheet.get("weapon_proficiency"), 0);
    let to_hit = mods[&ability] + prof;
    result.sheet.insert("to_hit".into(), json!(to_hit));
    let die = {
        let value = sheet_str(&result.sheet, "weapon_damage");
        if value.trim().is_empty() {
            "1d4".into()
        } else {
            value.trim().to_string()
        }
    };
    let damage = if mods[&ability] != 0 {
        format!("{die}{:+}", mods[&ability])
    } else {
        die
    };
    result.sheet.insert("damage".into(), json!(damage.clone()));
    result.sheet.insert(
        "weapons".into(),
        json!([{"name": if weapon.is_empty() { "Weapon" } else { weapon.as_str() }, "attack": format!("{to_hit:+} vs AC"), "damage": damage}]),
    );
    if !weapon.is_empty() {
        totals.insert(weapon, to_hit);
    }
    result.sheet.insert("skills".into(), map_i64(totals));
    let mut features: Vec<String> = cls.9.iter().map(|row| (*row).to_string()).collect();
    features.extend(race.4.iter().map(|row| (*row).to_string()));
    result
        .sheet
        .insert("features".into(), strings_json(&features));
    result.sheet.insert("species".into(), json!(race_name));
    result.sheet.insert("level".into(), json!(1));
    let gear = text_list(&result.sheet, "gear");
    result.sheet.insert("gear".into(), strings_json(&gear));
    result
}

fn fourth_races() -> Vec<FourthRace> {
    let insight = catalogues::creation_text("insight");
    vec![
        (
            "Dragonborn",
            &["STR", "CHA"],
            6,
            vec![("History", 2), ("Intimidate", 2)],
            &["Dragon breath", "Dragonborn fury"],
        ),
        (
            "Dwarf",
            &["CON", "WIS"],
            5,
            vec![("Dungeoneering", 2), ("Endurance", 2)],
            &[
                "Low-light vision",
                "Dwarven resilience",
                "Stand your ground",
            ],
        ),
        (
            "Eladrin",
            &["DEX", "INT"],
            6,
            vec![("Arcana", 2), ("History", 2)],
            &["Fey step", "Trance", "Extra trained skill"],
        ),
        (
            "Elf",
            &["DEX", "WIS"],
            7,
            vec![("Nature", 2), ("Perception", 2)],
            &["Elven accuracy", "Wild step", "Group awareness"],
        ),
        (
            "Half-elf",
            &["CON", "CHA"],
            6,
            vec![("Diplomacy", 2), (insight, 2)],
            &["Dilettante", "Group diplomacy"],
        ),
        (
            "Halfling",
            &["DEX", "CHA"],
            6,
            vec![("Acrobatics", 2), ("Thievery", 2)],
            &["Second chance", "Nimble reaction", "Bold"],
        ),
        (
            "Human",
            &[],
            6,
            vec![],
            &[
                "+2 to one ability",
                "Bonus feat",
                "Bonus at-will power",
                "Bonus trained skill",
                "+1 Fortitude, Reflex, Will",
            ],
        ),
        (
            "Tiefling",
            &["INT", "CHA"],
            6,
            vec![("Bluff", 2), ("Stealth", 2)],
            &["Infernal wrath", "Bloodhunt", "Fire resistance"],
        ),
    ]
}

fn fourth_classes() -> Vec<FourthClass> {
    let insight = catalogues::creation_text("insight");
    vec![
        (
            "Cleric",
            12,
            7,
            &[("Will", 2)],
            vec!["Religion"],
            vec!["Arcana", "Diplomacy", "Heal", "History", insight],
            3,
            "Chainmail",
            None,
            &["Channel Divinity", "Healer's lore", "Healing word"],
        ),
        (
            "Fighter",
            15,
            9,
            &[("Fortitude", 2)],
            vec![],
            vec!["Athletics", "Endurance", "Heal", "Intimidate", "Streetwise"],
            3,
            "Scale",
            Some("Heavy"),
            &[
                "Combat challenge",
                "Combat superiority",
                "Fighter weapon talent",
            ],
        ),
        (
            "Paladin",
            15,
            10,
            &[("Fortitude", 1), ("Reflex", 1), ("Will", 1)],
            vec!["Religion"],
            vec![
                "Diplomacy",
                "Endurance",
                "Heal",
                "History",
                insight,
                "Intimidate",
            ],
            3,
            "Plate",
            Some("Heavy"),
            &["Channel Divinity", "Divine challenge", "Lay on hands"],
        ),
        (
            "Ranger",
            12,
            6,
            &[("Fortitude", 1), ("Reflex", 1)],
            vec!["Dungeoneering|Nature"],
            vec![
                "Acrobatics",
                "Athletics",
                "Dungeoneering",
                "Endurance",
                "Heal",
                "Nature",
                "Perception",
                "Stealth",
            ],
            4,
            "Hide",
            None,
            &["Fighting style", "Hunter's quarry", "Prime shot"],
        ),
        (
            "Rogue",
            12,
            6,
            &[("Reflex", 2)],
            vec!["Stealth", "Thievery"],
            vec![
                "Acrobatics",
                "Athletics",
                "Bluff",
                "Dungeoneering",
                insight,
                "Intimidate",
                "Perception",
                "Streetwise",
            ],
            4,
            "Leather",
            None,
            &[
                "First strike",
                "Rogue tactics",
                "Rogue weapon talent",
                "Sneak attack 2d6",
            ],
        ),
        (
            "Warlock",
            12,
            6,
            &[("Reflex", 1), ("Will", 1)],
            vec!["Arcana"],
            vec![
                "Bluff",
                "History",
                insight,
                "Intimidate",
                "Religion",
                "Streetwise",
                "Thievery",
            ],
            4,
            "Leather",
            None,
            &[
                "Eldritch blast",
                "Eldritch pact",
                "Prime shot",
                "Shadow walk",
                "Warlock's curse",
            ],
        ),
        (
            "Warlord",
            12,
            7,
            &[("Fortitude", 1), ("Will", 1)],
            vec![],
            vec![
                "Athletics",
                "Diplomacy",
                "Endurance",
                "Heal",
                "History",
                "Intimidate",
            ],
            4,
            "Chainmail",
            Some("Heavy"),
            &["Combat leader", "Commanding presence", "Inspiring word"],
        ),
        (
            "Wizard",
            10,
            6,
            &[("Will", 2)],
            vec!["Arcana"],
            vec![
                "Diplomacy",
                "Dungeoneering",
                "History",
                insight,
                "Nature",
                "Religion",
            ],
            3,
            "Cloth",
            None,
            &[
                "Arcane implement mastery",
                "Cantrips",
                "Ritual casting",
                "Spellbook",
            ],
        ),
    ]
}

fn fifth_cost(score: i64) -> i64 {
    match score {
        8 => 0,
        9 => 1,
        10 => 2,
        11 => 3,
        12 => 4,
        13 => 5,
        14 => 7,
        15 => 9,
        _ => 99,
    }
}

fn fifth_rank(category: &str) -> i64 {
    match category {
        "light" => 1,
        "medium" => 2,
        "heavy" => 3,
        _ => 0,
    }
}

fn check_fifth(profile: &Value, draft: &Value) -> Check {
    let mut result = Check::new(draft);
    need_name(&mut result, "character");
    let rules = creation_rules(profile);
    let abilities = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
    let mut bought = ratings(&result.sheet, "point_buy");
    for name in abilities {
        bought.entry(name.to_string()).or_insert(10);
        if !(8..=15).contains(&bought[name]) {
            result.issue(format!(
                "{name} must be bought at 8–15 (it is {}).",
                bought[name]
            ));
        }
    }
    let mut stored_buy = BTreeMap::new();
    for name in abilities {
        stored_buy.insert(name.to_string(), bought[name]);
    }
    result.sheet.insert("point_buy".into(), map_i64(stored_buy));
    result.budget(
        "Ability points",
        abilities
            .iter()
            .map(|name| fifth_cost(bought[*name]))
            .sum::<i64>() as f64,
        as_int(rules.get("point_buy"), 27) as f64,
        "point_buy",
    );
    let races = fifth_races();
    let race_names: Vec<&str> = races.iter().map(|row| row.0).collect();
    let race_name = sheet_str(&result.sheet, "race");
    let race = if check_choice(&mut result, "race", &race_names, "Race") {
        races
            .iter()
            .find(|row| row.0 == race_name)
            .unwrap_or(&races[0])
    } else {
        &races[0]
    };
    let classes = fifth_classes();
    let class_names: Vec<&str> = classes.iter().map(|row| row.0).collect();
    let mut cls_name = sheet_str(&result.sheet, "class");
    let cls = if check_choice(&mut result, "class", &class_names, "Class") {
        classes.iter().find(|row| row.0 == cls_name)
    } else {
        None
    };
    let cls = if let Some(cls) = cls {
        cls
    } else {
        cls_name = "Fighter".into();
        classes.iter().find(|row| row.0 == "Fighter").unwrap()
    };
    let backgrounds = fifth_backgrounds();
    let bg_names: Vec<&str> = backgrounds.iter().map(|row| row.0).collect();
    let bg_name = sheet_str(&result.sheet, "background_choice");
    let bg = if check_choice(&mut result, "background_choice", &bg_names, "Background") {
        backgrounds
            .iter()
            .find(|row| row.0 == bg_name)
            .map(|row| row.1.clone())
            .unwrap_or_default()
    } else {
        vec![]
    };
    check_choice(
        &mut result,
        "alignment",
        &[
            "Lawful good",
            "Neutral good",
            "Chaotic good",
            "Lawful neutral",
            "Neutral",
            "Chaotic neutral",
            "Lawful evil",
            "Neutral evil",
            "Chaotic evil",
        ],
        "Alignment",
    );
    let mut scores = BTreeMap::new();
    for name in abilities {
        scores.insert(
            name.to_string(),
            bought[name]
                + race
                    .1
                    .iter()
                    .find(|row| row.0 == name)
                    .map(|row| row.1)
                    .unwrap_or(0),
        );
    }
    if race_name == "Half-elf" {
        let picks: Vec<String> = text_list(&result.sheet, "asi_choice")
            .into_iter()
            .filter(|name| abilities.contains(&name.as_str()) && name != "CHA")
            .collect();
        let unique: BTreeSet<_> = picks.iter().cloned().collect();
        if unique.len() != 2 {
            result.issue("A half-elf raises two abilities other than CHA by 1.");
        }
        for name in unique {
            *scores.get_mut(&name).unwrap() += 1;
        }
    }
    let mut mods = BTreeMap::new();
    for name in abilities {
        mods.insert(name.to_string(), d20_mod(scores[name]));
    }
    result
        .sheet
        .insert("scores".into(), map_i64(scores.clone()));
    result
        .sheet
        .insert("abilities".into(), map_i64(mods.clone()));
    result.sheet.insert("proficiency_bonus".into(), json!(2));
    let chosen = text_list(&result.sheet, "class_skills");
    for skill in &chosen {
        if !cls.4.contains(&skill.as_str()) {
            result.issue(format!(
                "{skill} is not a {} skill choice.",
                cls_name.to_lowercase()
            ));
        }
    }
    let unique_chosen: BTreeSet<_> = chosen.iter().cloned().collect();
    if unique_chosen.len() as i64 != cls.3 {
        result.issue(format!(
            "A {} chooses {} skills ({} chosen).",
            cls_name.to_lowercase(),
            cls.3,
            unique_chosen.len()
        ));
    }
    let overlap: Vec<String> = unique_chosen
        .iter()
        .filter(|name| bg.contains(&name.as_str()))
        .cloned()
        .collect();
    if !overlap.is_empty() {
        let mut sorted = overlap;
        sorted.sort();
        result.issue(format!(
            "{} already comes from the background; choose another.",
            sorted.join(", ")
        ));
    }
    let extra = text_list(&result.sheet, "extra_skills");
    let unique_extra: BTreeSet<_> = extra.iter().cloned().collect();
    if race_name == "Half-elf" && unique_extra.len() != 2 {
        result.issue("A half-elf chooses two more skills.");
    }
    let mut proficient: BTreeSet<String> = unique_chosen;
    proficient.extend(bg.iter().map(|name| (*name).to_string()));
    proficient.extend(race.3.iter().map(|name| (*name).to_string()));
    if race_name == "Half-elf" {
        proficient.extend(unique_extra);
    }
    let expertise: BTreeSet<String> = if cls.0 == "Rogue" {
        text_list(&result.sheet, "expertise").into_iter().collect()
    } else {
        BTreeSet::new()
    };
    if cls.0 == "Rogue" {
        if expertise.len() != 2 {
            result.issue("A rogue picks two expertise proficiencies.");
        }
        for skill in &expertise {
            if skill != "Thieves' tools" && !proficient.contains(skill) {
                result.issue(format!(
                    "Expertise in {skill} needs proficiency in it first."
                ));
            }
        }
    }
    let mut prof_list: Vec<String> = proficient.iter().cloned().collect();
    prof_list.sort();
    if cls.0 == "Rogue" {
        prof_list.push("Thieves' tools".into());
    }
    result
        .sheet
        .insert("proficiencies".into(), strings_json(&prof_list));
    let mut totals = BTreeMap::new();
    for name in catalogues::creation_fifth_skills() {
        let ability = catalogues::creation_fifth_skill(name).unwrap();
        let mut bonus = mods[ability];
        if proficient.contains(*name) {
            bonus += 2 * if expertise.contains(*name) { 2 } else { 1 };
        }
        totals.insert((*name).to_string(), bonus);
    }
    let save_names = [
        ("STR", "Strength save"),
        ("DEX", "Dexterity save"),
        ("CON", "Constitution save"),
        ("INT", "Intelligence save"),
        ("WIS", "Wisdom save"),
        ("CHA", "Charisma save"),
    ];
    let mut saves = BTreeMap::new();
    for (ability, label) in save_names {
        let value = mods[ability] + if cls.2.contains(&ability) { 2 } else { 0 };
        saves.insert(label.to_string(), value);
        totals.insert(label.to_string(), value);
    }
    result.sheet.insert("saves".into(), map_i64(saves));
    let armour_table = fifth_armour();
    let mut armour_name = sheet_str(&result.sheet, "armour");
    if armour_name.is_empty() {
        armour_name = "None".into();
    }
    let mut armour = armour_table
        .iter()
        .find(|row| row.0 == armour_name)
        .copied();
    if armour.is_none() {
        result.issue(format!("{armour_name} is not armour in these rules."));
        armour = armour_table.iter().find(|row| row.0 == "None").copied();
    }
    let armour = armour.unwrap();
    let allowed = cls.5.split('+').next().unwrap_or("none");
    if fifth_rank(armour.3) > fifth_rank(allowed) {
        result.issue(format!(
            "A {} is not proficient with {} armour.",
            cls_name.to_lowercase(),
            armour.3
        ));
    }
    let shield = sheet_str(&result.sheet, "shield") == "Yes";
    if shield && !cls.5.contains("shield") {
        result.issue(format!(
            "A {} is not proficient with shields.",
            cls_name.to_lowercase()
        ));
    }
    if armour.5 != 0 && scores["STR"] < armour.5 {
        result.issue(format!(
            "{armour_name} needs STR {} (speed −10 ft otherwise).",
            armour.5
        ));
    }
    if cls.0 == "Druid"
        && [
            "Chain shirt",
            "Scale mail",
            "Breastplate",
            "Half plate",
            "Ring mail",
            "Chain mail",
            "Splint",
            "Plate",
        ]
        .contains(&armour_name.as_str())
    {
        result.issue("Druids will not wear metal armour.");
    }
    let ac = if armour_name == "None" && cls.0 == "Barbarian" {
        10 + mods["DEX"] + mods["CON"]
    } else if armour_name == "None" && cls.0 == "Monk" && !shield {
        10 + mods["DEX"] + mods["WIS"]
    } else {
        armour.1 + mods["DEX"].min(armour.2)
    } + if shield { 2 } else { 0 };
    result.sheet.insert("ac".into(), json!(ac));
    let mut features: Vec<String> = cls.6.iter().map(|row| (*row).to_string()).collect();
    if armour.4 {
        features.push("Stealth at disadvantage (armour)".into());
    }
    let hp = (cls.1 + mods["CON"] + i64::from(race_name == "Hill dwarf")).max(1);
    result.sheet.insert("hp".into(), json!(hp));
    result.sheet.insert("max_hp".into(), json!(hp));
    result.sheet.insert("initiative".into(), json!(mods["DEX"]));
    result
        .sheet
        .insert("speed".into(), json!(format!("{} ft", race.2)));
    let weapons = fifth_weapons();
    let mut weapon = sheet_str(&result.sheet, "weapon");
    if !weapons.iter().any(|row| row.0 == weapon) {
        result.issue("Choose a weapon.");
        weapon = "Club".into();
    }
    let weapon_row = weapons.iter().find(|row| row.0 == weapon).unwrap();
    let mut proficient_weapon = weapon_row.3 == "simple"
        || ["Barbarian", "Fighter", "Paladin", "Ranger"].contains(&cls.0)
        || fifth_simple_plus(cls.0).contains(&weapon.as_str());
    if ["Wizard", "Sorcerer"].contains(&cls.0)
        && !["Dagger", "Quarterstaff", "Light crossbow", "Club"].contains(&weapon.as_str())
    {
        proficient_weapon = false;
    }
    if !proficient_weapon {
        result.issue(format!(
            "A {} is not proficient with a {}.",
            cls_name.to_lowercase(),
            weapon.to_lowercase()
        ));
    }
    let used = if weapon_row.4 == "ranged" {
        mods["DEX"]
    } else if weapon_row.4 == "finesse" {
        mods["STR"].max(mods["DEX"])
    } else {
        mods["STR"]
    };
    let to_hit = used + if proficient_weapon { 2 } else { 0 };
    result.sheet.insert("to_hit".into(), json!(to_hit));
    let damage = if used != 0 {
        format!("{}{used:+}", weapon_row.1)
    } else {
        weapon_row.1.to_string()
    };
    result.sheet.insert("damage".into(), json!(damage.clone()));
    result.sheet.insert(
        "weapons".into(),
        json!([{"name": weapon, "attack": format!("{to_hit:+}"), "damage": format!("{damage} {}", weapon_row.2)}]),
    );
    totals.insert(weapon, to_hit);
    result.sheet.insert("skills".into(), map_i64(totals));
    features.extend(race.4.iter().map(|row| (*row).to_string()));
    if !bg_name.is_empty() {
        features.push(format!("Background: {bg_name}"));
    }
    result
        .sheet
        .insert("features".into(), strings_json(&features));
    result.sheet.insert("species".into(), json!(race_name));
    result.sheet.insert("level".into(), json!(1));
    let mut languages = text_list(&result.sheet, "languages");
    if languages.is_empty() {
        languages.push("Common".into());
    }
    result
        .sheet
        .insert("languages".into(), strings_json(&languages));
    let spells = text_list(&result.sheet, "spells");
    if cls.7 && spells.is_empty() {
        result.issue(format!(
            "List the {}'s cantrips and first-level spells.",
            cls_name.to_lowercase()
        ));
    }
    result.sheet.insert("spells".into(), strings_json(&spells));
    let gear = text_list(&result.sheet, "gear");
    result.sheet.insert("gear".into(), strings_json(&gear));
    result
}

fn fifth_simple_plus(class: &str) -> &'static [&'static str] {
    match class {
        "Bard" | "Rogue" => &["Longsword", "Rapier", "Shortsword"],
        "Monk" => &["Shortsword"],
        "Druid" => &["Scimitar"],
        _ => &[],
    }
}

fn fifth_races() -> Vec<FifthRace> {
    vec![
        (
            "Human",
            &[
                ("STR", 1),
                ("DEX", 1),
                ("CON", 1),
                ("INT", 1),
                ("WIS", 1),
                ("CHA", 1),
            ],
            30,
            &[],
            &["Extra language"],
        ),
        (
            "Hill dwarf",
            &[("CON", 2), ("WIS", 1)],
            25,
            &[],
            &[
                "Darkvision",
                "Dwarven resilience",
                "Stonecunning",
                "Dwarven toughness (+1 HP/level)",
            ],
        ),
        (
            "High elf",
            &[("DEX", 2), ("INT", 1)],
            30,
            &["Perception"],
            &["Darkvision", "Fey ancestry", "Trance", "Cantrip (INT)"],
        ),
        (
            "Lightfoot halfling",
            &[("DEX", 2), ("CHA", 1)],
            25,
            &[],
            &[
                "Lucky",
                "Brave",
                "Halfling nimbleness",
                "Naturally stealthy",
            ],
        ),
        (
            "Dragonborn",
            &[("STR", 2), ("CHA", 1)],
            30,
            &[],
            &[
                "Draconic ancestry",
                "Breath weapon 2d6",
                "Damage resistance",
            ],
        ),
        (
            "Rock gnome",
            &[("INT", 2), ("CON", 1)],
            25,
            &[],
            &["Darkvision", "Gnome cunning", "Artificer's lore", "Tinker"],
        ),
        (
            "Half-elf",
            &[("CHA", 2)],
            30,
            &[],
            &[
                "Darkvision",
                "Fey ancestry",
                "Skill versatility (two skills)",
            ],
        ),
        (
            "Half-orc",
            &[("STR", 2), ("CON", 1)],
            30,
            &["Intimidation"],
            &["Darkvision", "Relentless endurance", "Savage attacks"],
        ),
        (
            "Tiefling",
            &[("CHA", 2), ("INT", 1)],
            30,
            &[],
            &["Darkvision", "Hellish resistance", "Infernal legacy"],
        ),
    ]
}

fn fifth_classes() -> Vec<FifthClass> {
    let insight = catalogues::creation_text("insight");
    let all = catalogues::creation_fifth_skills().to_vec();
    vec![
        (
            "Barbarian",
            12,
            &["STR", "CON"],
            2,
            vec![
                "Animal Handling",
                "Athletics",
                "Intimidation",
                "Nature",
                "Perception",
                "Survival",
            ],
            "medium+shield",
            &["Rage (2/day)", "Unarmoured defence (10 + DEX + CON)"],
            false,
        ),
        (
            "Bard",
            8,
            &["DEX", "CHA"],
            3,
            all,
            "light",
            &["Spellcasting (CHA)", "Bardic inspiration (d6)"],
            true,
        ),
        (
            "Cleric",
            8,
            &["WIS", "CHA"],
            2,
            vec!["History", insight, "Medicine", "Persuasion", "Religion"],
            "medium+shield",
            &["Spellcasting (WIS)", "Divine domain"],
            true,
        ),
        (
            "Druid",
            8,
            &["INT", "WIS"],
            2,
            vec![
                "Arcana",
                "Animal Handling",
                insight,
                "Medicine",
                "Nature",
                "Perception",
                "Religion",
                "Survival",
            ],
            "medium+shield",
            &["Druidic", "Spellcasting (WIS)"],
            true,
        ),
        (
            "Fighter",
            10,
            &["STR", "CON"],
            2,
            vec![
                "Acrobatics",
                "Animal Handling",
                "Athletics",
                "History",
                insight,
                "Intimidation",
                "Perception",
                "Survival",
            ],
            "heavy+shield",
            &["Fighting style", "Second wind"],
            false,
        ),
        (
            "Monk",
            8,
            &["STR", "DEX"],
            2,
            vec![
                "Acrobatics",
                "Athletics",
                "History",
                insight,
                "Religion",
                "Stealth",
            ],
            "none",
            &["Unarmoured defence (10 + DEX + WIS)", "Martial arts (d4)"],
            false,
        ),
        (
            "Paladin",
            10,
            &["WIS", "CHA"],
            2,
            vec![
                "Athletics",
                insight,
                "Intimidation",
                "Medicine",
                "Persuasion",
                "Religion",
            ],
            "heavy+shield",
            &["Divine sense", "Lay on hands (5 HP)"],
            false,
        ),
        (
            "Ranger",
            10,
            &["STR", "DEX"],
            3,
            vec![
                "Animal Handling",
                "Athletics",
                insight,
                "Investigation",
                "Nature",
                "Perception",
                "Stealth",
                "Survival",
            ],
            "medium+shield",
            &["Favoured enemy", "Natural explorer"],
            false,
        ),
        (
            "Rogue",
            8,
            &["DEX", "INT"],
            4,
            vec![
                "Acrobatics",
                "Athletics",
                "Deception",
                insight,
                "Intimidation",
                "Investigation",
                "Perception",
                "Performance",
                "Persuasion",
                "Sleight of Hand",
                "Stealth",
            ],
            "light",
            &[
                "Expertise (two skills)",
                "Sneak attack 1d6",
                "Thieves' cant",
            ],
            false,
        ),
        (
            "Sorcerer",
            6,
            &["CON", "CHA"],
            2,
            vec![
                "Arcana",
                "Deception",
                insight,
                "Intimidation",
                "Persuasion",
                "Religion",
            ],
            "none",
            &["Spellcasting (CHA)", "Sorcerous origin"],
            true,
        ),
        (
            "Warlock",
            8,
            &["WIS", "CHA"],
            2,
            vec![
                "Arcana",
                "Deception",
                "History",
                "Intimidation",
                "Investigation",
                "Nature",
                "Religion",
            ],
            "light",
            &["Otherworldly patron", "Pact magic (CHA)"],
            true,
        ),
        (
            "Wizard",
            6,
            &["INT", "WIS"],
            2,
            vec![
                "Arcana",
                "History",
                insight,
                "Investigation",
                "Medicine",
                "Religion",
            ],
            "none",
            &["Spellcasting (INT)", "Arcane recovery"],
            true,
        ),
    ]
}

fn fifth_backgrounds() -> Vec<(&'static str, Vec<&'static str>)> {
    let insight = catalogues::creation_text("insight");
    vec![
        ("Acolyte", vec![insight, "Religion"]),
        ("Charlatan", vec!["Deception", "Sleight of Hand"]),
        ("Criminal", vec!["Deception", "Stealth"]),
        ("Entertainer", vec!["Acrobatics", "Performance"]),
        ("Folk Hero", vec!["Animal Handling", "Survival"]),
        ("Guild Artisan", vec![insight, "Persuasion"]),
        ("Hermit", vec!["Medicine", "Religion"]),
        ("Noble", vec!["History", "Persuasion"]),
        ("Outlander", vec!["Athletics", "Survival"]),
        ("Sage", vec!["Arcana", "History"]),
        ("Sailor", vec!["Athletics", "Perception"]),
        ("Soldier", vec!["Athletics", "Intimidation"]),
        ("Urchin", vec!["Sleight of Hand", "Stealth"]),
    ]
}

fn fifth_armour() -> &'static [(&'static str, i64, i64, &'static str, bool, i64)] {
    &[
        ("None", 10, 99, "none", false, 0),
        ("Padded", 11, 99, "light", true, 0),
        ("Leather", 11, 99, "light", false, 0),
        ("Studded leather", 12, 99, "light", false, 0),
        ("Hide", 12, 2, "medium", false, 0),
        ("Chain shirt", 13, 2, "medium", false, 0),
        ("Scale mail", 14, 2, "medium", true, 0),
        ("Breastplate", 14, 2, "medium", false, 0),
        ("Half plate", 15, 2, "medium", true, 0),
        ("Ring mail", 14, 0, "heavy", true, 0),
        ("Chain mail", 16, 0, "heavy", true, 13),
        ("Splint", 17, 0, "heavy", true, 15),
        ("Plate", 18, 0, "heavy", true, 15),
    ]
}

fn fifth_weapons() -> &'static [(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static str,
)] {
    &[
        ("Club", "1d4", "bludgeoning", "simple", ""),
        ("Dagger", "1d4", "piercing", "simple", "finesse"),
        ("Handaxe", "1d6", "slashing", "simple", ""),
        ("Mace", "1d6", "bludgeoning", "simple", ""),
        ("Quarterstaff", "1d6", "bludgeoning", "simple", ""),
        ("Spear", "1d6", "piercing", "simple", ""),
        ("Light crossbow", "1d8", "piercing", "simple", "ranged"),
        ("Shortbow", "1d6", "piercing", "simple", "ranged"),
        ("Battleaxe", "1d8", "slashing", "martial", ""),
        ("Longsword", "1d8", "slashing", "martial", ""),
        ("Rapier", "1d8", "piercing", "martial", "finesse"),
        ("Scimitar", "1d6", "slashing", "martial", "finesse"),
        ("Shortsword", "1d6", "piercing", "martial", "finesse"),
        ("Warhammer", "1d8", "bludgeoning", "martial", ""),
        ("Greataxe", "1d12", "slashing", "martial", ""),
        ("Greatsword", "2d6", "slashing", "martial", ""),
        ("Longbow", "1d8", "piercing", "martial", "ranged"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_written_draft_needs_a_name_and_a_trait() {
        let profile = json!({"id": "blank", "family": "blank", "sheet": "written"});
        let (_, result) = check_draft(&profile, &json!({}), None);
        let issues = result["issues"].as_array().unwrap();
        assert!(issues.iter().any(|row| row == "Name your character."));
        assert!(issues
            .iter()
            .any(|row| row == "Give them at least one trait."));
    }

    #[test]
    fn a_percentile_roll_fills_eight_characteristics() {
        let profile = json!({"creation": {"template": "percentile"}});
        let (draft, _) = check_draft(&profile, &json!({}), Some("characteristics"));
        assert_eq!(draft["characteristics"].as_object().unwrap().len(), 8);
        assert_eq!(draft["method"], "rolled");
    }

    #[test]
    fn a_dice_draft_needs_dice_and_a_health_split() {
        let profile = json!({"sheet": "dice"});
        let (_, result) = check_draft(&profile, &json!({}), None);
        let issues = result["issues"].as_array().unwrap();
        assert!(issues.iter().any(|row| row == "Name your character."));
        assert!(issues
            .iter()
            .any(|row| row == "Dice: a level-1 character has exactly 4 dice."));
        assert!(issues
            .iter()
            .any(|row| row == "Health and Sanity must add to 25 (they add to 0)."));
    }

    #[test]
    fn a_character_list_refuses_an_unfinished_sheet() {
        let profile = json!({"sheet": "written"});
        let err = own_characters(&profile, &json!([{"id": "ada", "name": "Ada"}])).unwrap_err();
        assert!(err.contains("Ada"), "{err}");
        assert!(err.contains("trait"), "{err}");
    }

    #[test]
    fn a_character_list_keeps_unique_ids() {
        let profile = json!({"sheet": "written"});
        let saved = own_characters(
            &profile,
            &json!([
                {"id": "Ada!", "name": "Ada", "traits": ["keen"]},
                {"name": "Ada", "traits": ["steady"]},
            ]),
        )
        .unwrap();
        let ids: Vec<_> = saved
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(ids, ["ada", "ada-2"]);
    }

    #[test]
    fn a_dice_sheet_names_the_forge_and_the_health_split() {
        let profile = json!({"id": "bound", "sheet": "dice"});
        let sheet = schema(&profile);
        assert_eq!(
            catalogues::creation_kind(&profile),
            catalogues::CreationKind::Dice
        );
        assert_eq!(sheet["template"], catalogues::creation_template(&profile));
        assert_eq!(sheet["forge"], json!(true));
        let sections = sheet["sections"].as_array().unwrap();
        assert!(sections.iter().any(|row| row["kind"] == "dice"));
        assert!(sections.iter().any(|row| row["id"] == "vitals"));
    }

    #[test]
    fn a_percentile_sheet_rolls_characteristics_and_lists_occupations() {
        let profile = json!({"id": "investigator", "creation": {"template": "percentile"}});
        let sheet = schema(&profile);
        assert_eq!(sheet["template"], "percentile");
        let characteristics = sheet["sections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "characteristics")
            .unwrap();
        assert_eq!(characteristics["roll"], json!(true));
        let occupations = sheet["sections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "identity")
            .unwrap()["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["key"] == "occupation")
            .unwrap()["options"]
            .as_array()
            .unwrap();
        assert!(occupations.len() > 3, "{occupations:?}");
    }

    #[test]
    fn shipped_dice_premades_pass_the_creation_rules() {
        let catalog = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/dmcore/catalog_characters");
        let mut rows = Vec::new();
        for entry in std::fs::read_dir(&catalog).unwrap() {
            let path = entry.unwrap().path();
            let Some(stem) = path.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            let profile = json!({"id": stem, "sheet": "dice"});
            let found = premades(&profile, Some(&catalog));
            if found.iter().any(|row| {
                row["issues"]
                    .as_array()
                    .is_some_and(|issues| issues.is_empty())
                    && row["sheet"].get("dice").is_some()
            }) {
                rows = found;
                break;
            }
        }
        let ready: Vec<_> = rows
            .iter()
            .filter(|row| row["issues"].as_array().unwrap().is_empty())
            .collect();
        assert_eq!(ready.len(), 3, "{rows:?}");
        assert_eq!(ready[0]["name"], "Ada Thorne");
    }
}
