//! Family creation rules. Studio used to ask `creation.check_draft` through
//! `build_catalog.py`. The same budgets, derived numbers, and issues now run
//! in process.

use serde_json::{Map, Value, json};

pub fn check_draft(
    ruleset: &str,
    profile: &Value,
    sheet: &Value,
    roll: Option<&str>,
) -> (Value, Value) {
    let mut draft = if sheet.is_object() {
        sheet.clone()
    } else {
        json!({})
    };
    let mut result = check(ruleset, profile, &draft, None);
    if let Some(section) = roll.filter(|name| !name.is_empty()) {
        let rolled = check(ruleset, profile, &draft, Some(section));
        if let (Some(before), Some(after)) = (
            result.get("sheet").and_then(Value::as_object),
            rolled.get("sheet").and_then(Value::as_object),
        ) {
            for (key, value) in after {
                if before.get(key) != Some(value) {
                    draft[key] = value.clone();
                }
            }
        }
        result = check(ruleset, profile, &draft, None);
    }
    (draft, result)
}

fn check(ruleset: &str, profile: &Value, draft: &Value, roll: Option<&str>) -> Value {
    let mut result = ResultSheet::new(draft);
    match template_id(ruleset, profile) {
        "dicebound" => check_dicebound(profile, roll, &mut result),
        "percentile" => check_percentile(profile, roll, &mut result),
        "ember" => check_ember(profile, roll, &mut result),
        "ore" => check_ore(profile, roll, &mut result),
        "fitd" => check_fitd(profile, roll, &mut result),
        "gumshoe" => check_gumshoe(profile, roll, &mut result),
        "osr" => check_osr(profile, roll, &mut result),
        "tiny" => check_tiny(profile, roll, &mut result),
        "icrpg" => check_icrpg(profile, roll, &mut result),
        "gurps" => check_gurps(profile, roll, &mut result),
        "d20" => check_d20(profile, roll, &mut result),
        "fourth" => check_fourth(profile, roll, &mut result),
        "fifth" => check_fifth(profile, roll, &mut result),
        "fate" => check_fate(profile, roll, &mut result),
        "storyteller" => check_storyteller(profile, roll, &mut result),
        "amber" => check_amber(profile, roll, &mut result),
        "quorum" => check_quorum(profile, roll, &mut result),
        "pool" => check_pool(profile, roll, &mut result),
        _ => check_written(profile, roll, &mut result),
    }
    let name = result
        .sheet
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    result.sheet["name"] = json!(name);
    result.to_value()
}

fn template_id(ruleset: &str, profile: &Value) -> &'static str {
    let rules = creation_rules(profile);
    let named = rules
        .get("template")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if let Some(found) = known_template(named) {
        return found;
    }
    if profile.get("quorum").is_some_and(truthy) {
        return "quorum";
    }
    let mapped = family_for(ruleset);
    let family = if family_template(&mapped).is_none() {
        profile
            .get("family")
            .and_then(Value::as_str)
            .unwrap_or(mapped.as_str())
            .to_string()
    } else {
        mapped
    };
    if profile.get("sheet").and_then(Value::as_str) == Some("dice") {
        return "dicebound";
    }
    family_template(&family).unwrap_or("written")
}

fn known_template(name: &str) -> Option<&'static str> {
    Some(match name {
        "amber" => "amber",
        "d20" => "d20",
        "dicebound" => "dicebound",
        "ember" => "ember",
        "fate" => "fate",
        "fifth" => "fifth",
        "fitd" => "fitd",
        "fourth" => "fourth",
        "gumshoe" => "gumshoe",
        "gurps" => "gurps",
        "icrpg" => "icrpg",
        "ore" => "ore",
        "osr" => "osr",
        "percentile" => "percentile",
        "pool" => "pool",
        "quorum" => "quorum",
        "storyteller" => "storyteller",
        "tiny" => "tiny",
        "written" => "written",
        _ => return None,
    })
}

fn family_for(ruleset: &str) -> String {
    match ruleset.trim().to_ascii_lowercase().as_str() {
        "dicebound" => "dicebound".into(),
        "coc7" | "brp" => "brp".into(),
        "ember-lite" => "ember".into(),
        "ore" => "ore".into(),
        "fitd" => "fitd".into(),
        "gumshoe" => "gumshoe".into(),
        "osr" => "osr".into(),
        "tiny" => "tiny".into(),
        "icrpg" => "icrpg".into(),
        "gurps" => "gurps".into(),
        "d20" => "d20".into(),
        "fourth" => "fourth".into(),
        "fifth" => "fifth".into(),
        "fate" | "contextbound" => "fate".into(),
        "storyteller" => "storyteller".into(),
        "amber" => "amber".into(),
        "quorum" => "quorum".into(),
        "pool" => "pool".into(),
        other => other.to_string(),
    }
}

fn family_template(family: &str) -> Option<&'static str> {
    Some(match family {
        "dicebound" => "dicebound",
        "brp" => "percentile",
        "ember" => "ember",
        "ore" => "ore",
        "fitd" => "fitd",
        "gumshoe" => "gumshoe",
        "osr" => "osr",
        "tiny" => "tiny",
        "icrpg" => "icrpg",
        "gurps" => "gurps",
        "d20" => "d20",
        "fourth" => "fourth",
        "fifth" => "fifth",
        "fate" => "fate",
        "storyteller" => "storyteller",
        "amber" => "amber",
        "quorum" => "quorum",
        "pool" => "pool",
        _ => return None,
    })
}

struct ResultSheet {
    sheet: Value,
    issues: Vec<String>,
    budgets: Vec<Value>,
}

impl ResultSheet {
    fn new(draft: &Value) -> Self {
        Self {
            sheet: if draft.is_object() {
                draft.clone()
            } else {
                json!({})
            },
            issues: Vec::new(),
            budgets: Vec::new(),
        }
    }

    fn issue(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !self.issues.iter().any(|row| row == &text) {
            self.issues.push(text);
        }
    }

    fn budget(&mut self, label: &str, used: f64, total: f64, section: &str) {
        self.budgets.push(json!({
            "label": label,
            "used": json_num(used),
            "total": json_num(total),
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
            "sheet": self.sheet,
            "issues": self.issues,
            "budgets": self.budgets,
        })
    }
}

fn json_num(value: f64) -> Value {
    if value.fract() == 0.0 && value >= i64::MIN as f64 && value <= i64::MAX as f64 {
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

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().unwrap_or(0.0) != 0.0,
        Value::String(text) => !text.is_empty(),
        Value::Array(rows) => !rows.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

fn as_int(value: Option<&Value>, default: i64) -> i64 {
    match value {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|n| n as i64))
            .unwrap_or(default),
        Some(Value::String(text)) => text.trim().parse().unwrap_or(default),
        Some(Value::Bool(flag)) => i64::from(*flag),
        _ => default,
    }
}

fn as_int_key(sheet: &Value, key: &str, default: i64) -> i64 {
    as_int(sheet.get(key), default)
}

fn ratings(sheet: &Value, key: &str) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(raw) = sheet.get(key).and_then(Value::as_object) {
        for (name, value) in raw {
            if name.trim().is_empty() {
                continue;
            }
            out.insert(name.clone(), json!(as_int(Some(value), 0)));
        }
    }
    out
}

fn rated(map: &Map<String, Value>, name: &str, default: i64) -> i64 {
    map.get(name).and_then(Value::as_i64).unwrap_or(default)
}

fn text_list(sheet: &Value, key: &str) -> Vec<String> {
    let raw = sheet.get(key);
    let rows: Vec<Value> = if let Some(text) = raw.and_then(Value::as_str) {
        text.lines().map(|line| json!(line)).collect()
    } else if let Some(list) = raw.and_then(Value::as_array) {
        list.clone()
    } else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in rows {
        let line = if let Some(map) = item.as_object() {
            map.get("name")
                .or_else(|| map.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        } else if item.is_null() {
            String::new()
        } else if let Some(text) = item.as_str() {
            text.to_string()
        } else {
            item.to_string()
        };
        let line = line.trim().to_string();
        if !line.is_empty() {
            out.push(line);
        }
    }
    out
}

fn need_name(result: &mut ResultSheet, noun: &str) {
    if result
        .sheet
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        result.issue(format!("Name your {noun}."));
    }
}

fn creation_rules(profile: &Value) -> Map<String, Value> {
    let mut merged = profile
        .pointer("/rules/creation")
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

fn rule_int(rules: &Map<String, Value>, key: &str, default: i64) -> i64 {
    as_int(rules.get(key), default)
}

fn lineage(profile: &Value) -> Vec<String> {
    ["id", "forked_from"]
        .into_iter()
        .filter_map(|key| {
            profile
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        })
        .collect()
}

fn check_choice(result: &mut ResultSheet, key: &str, options: &[&str], label: &str) -> bool {
    let value = result
        .sheet
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let noun = label.to_lowercase();
    let article = if noun.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    if value.is_empty() {
        result.issue(format!("Choose {article} {noun}."));
        return false;
    }
    if !options.iter().any(|option| *option == value) {
        result.issue(format!("{value} is not {article} {noun} in these rules."));
        return false;
    }
    true
}

fn check_ratings(
    result: &mut ResultSheet,
    key: &str,
    names: &[String],
    low: i64,
    high: i64,
    label: &str,
) -> Map<String, Value> {
    let rated_map = ratings(&result.sheet, key);
    for name in rated_map.keys() {
        if !names.iter().any(|row| row == name) {
            result.issue(format!(
                "{name} is not one of the {}.",
                label.to_lowercase()
            ));
        }
    }
    let mut out = Map::new();
    for name in names {
        let value = rated(&rated_map, name, low);
        if value < low || value > high {
            result.issue(format!(
                "{name} must be {low}–{high} at creation (it is {value})."
            ));
        }
        out.insert(name.clone(), json!(value));
    }
    out
}

fn names_of(profile: &Value, key: &str, fallback: &[&str]) -> Vec<String> {
    let sheet = profile
        .pointer("/procedures/sheet")
        .filter(|sheet| {
            sheet.as_object().is_some_and(|map| {
                map.values()
                    .any(|value| value.as_array().is_some_and(|rows| !rows.is_empty()))
            })
        })
        .or_else(|| profile.get("rules"));
    if let Some(rows) = sheet.and_then(|row| row.get(key)).and_then(Value::as_array) {
        let names: Vec<String> = rows
            .iter()
            .filter_map(|item| item.as_str().map(str::trim).filter(|text| !text.is_empty()))
            .map(str::to_string)
            .collect();
        if !names.is_empty() {
            return names;
        }
    }
    fallback.iter().map(|name| (*name).to_string()).collect()
}

fn strings(profile: &Value, key: &str, fallback: &[&str]) -> Vec<String> {
    if let Some(rows) = profile.get(key).and_then(Value::as_array) {
        let names: Vec<String> = rows
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        if !names.is_empty() {
            return names;
        }
    }
    fallback.iter().map(|name| (*name).to_string()).collect()
}

struct Rng {
    state: u64,
}

impl Rng {
    fn entropy() -> Self {
        let mut bytes = [0u8; 8];
        let _ = getrandom::fill(&mut bytes);
        let mut state = u64::from_le_bytes(bytes);
        if state == 0 {
            state = 1;
        }
        Self { state }
    }

    fn next(&mut self) -> u64 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        self.state
    }

    fn randint(&mut self, low: i64, high: i64) -> i64 {
        let span = (high - low + 1).max(1) as u64;
        low + (self.next() % span) as i64
    }
}

fn whole(value: Option<&Value>, default: i64) -> i64 {
    match value {
        Some(Value::Number(number)) if number.as_i64().is_some() => number.as_i64().unwrap(),
        _ => default,
    }
}

include!("creation_families.rs");

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;

    fn repo() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf()
    }

    fn python_check(ruleset: &str, profile: &Value, sheet: &Value) -> Value {
        let engine = repo().join("engine");
        let script = r#"
import json, sys
from dmcore import creation
payload = json.load(sys.stdin)
draft, result = creation.check_draft(payload["id"], payload["sheet"], profile=payload["profile"])
json.dump({"sheet": draft, "result": result}, sys.stdout)
"#;
        let mut command = Command::new("python3");
        command
            .arg("-c")
            .arg(script)
            .current_dir(&engine)
            .env("PYTHONPATH", &engine)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = command.spawn().expect("python");
        use std::io::Write;
        child
            .stdin
            .take()
            .unwrap()
            .write_all(
                json!({"id": ruleset, "profile": profile, "sheet": sheet})
                    .to_string()
                    .as_bytes(),
            )
            .unwrap();
        let output = child.wait_with_output().expect("check");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).expect("python check")
    }

    #[test]
    fn shipped_premades_match_python_creation_check() {
        let dump: Value = serde_json::from_str(include_str!(concat!(
            env!("OUT_DIR"),
            "/catalog_runtime.json"
        )))
        .unwrap();
        let profiles = dump["profiles"].as_object().unwrap();
        let shipped = dump["shipped"].as_object().unwrap();
        let mut checked = 0;
        let mut mismatches = Vec::new();
        for (id, profile) in profiles {
            let rows = shipped
                .get(id)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for row in rows {
                let sheet = row.get("draft").cloned().unwrap_or(row.clone());
                let name = sheet.get("name").and_then(Value::as_str).unwrap_or("");
                let (_, rust) = check_draft(id, profile, &sheet, None);
                let python = python_check(id, profile, &sheet);
                if rust["ok"] != python["result"]["ok"]
                    || rust["issues"] != python["result"]["issues"]
                    || rust["sheet"] != python["result"]["sheet"]
                {
                    mismatches.push(format!(
                        "{id} {name}: rust ok={} issues={:?} python ok={} issues={:?} sheet_eq={}",
                        rust["ok"],
                        rust["issues"],
                        python["result"]["ok"],
                        python["result"]["issues"],
                        rust["sheet"] == python["result"]["sheet"]
                    ));
                    if rust["sheet"] != python["result"]["sheet"] {
                        if let (Some(left), Some(right)) = (
                            rust["sheet"].as_object(),
                            python["result"]["sheet"].as_object(),
                        ) {
                            for key in left.keys().chain(right.keys()) {
                                if left.get(key) != right.get(key) {
                                    mismatches.push(format!(
                                        "  {key}: rust {:?} python {:?}",
                                        left.get(key),
                                        right.get(key)
                                    ));
                                }
                            }
                        }
                    }
                }
                checked += 1;
            }
        }
        assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
        assert!(checked >= 50, "checked {checked} premades");
    }

    #[test]
    fn a_coc_strength_of_ninety_is_refused() {
        let dump: Value = serde_json::from_str(include_str!(concat!(
            env!("OUT_DIR"),
            "/catalog_runtime.json"
        )))
        .unwrap();
        let profile = dump["profiles"]["coc7"].clone();
        let mut sheet = dump["shipped"]["coc7"][0]["draft"].clone();
        sheet["characteristics"]["STR"] = json!(90);
        let (_, rust) = check_draft("coc7", &profile, &sheet, None);
        let python = python_check("coc7", &profile, &sheet);
        assert_eq!(rust["ok"], json!(false));
        assert_eq!(rust["issues"], python["result"]["issues"]);
    }
}
