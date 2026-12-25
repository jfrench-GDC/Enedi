//! Pure, versioned checks. The campaign owns the plan. A draw request has
//! no side effects and can be resumed from its inputs and physical faces.
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, String>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Program {
    version: u32,
    #[serde(default)]
    sources: Vec<String>,
    #[serde(default)]
    specialties: Vec<String>,
    #[serde(default)]
    aliases: BTreeMap<String, String>,
    setup: Vec<(String, Value)>,
    draws: Vec<Draw>,
    resolve: Vec<(String, Value)>,
    report: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Draw {
    count: Value,
    sides: Value,
    #[serde(default)]
    together: bool,
    #[serde(default)]
    zero_face: bool,
    #[serde(default)]
    again: Option<Value>,
}
struct Frame<'a> {
    data: &'a Value,
    program: &'a Program,
    vars: BTreeMap<String, Value>,
    budget: usize,
}

fn number(value: &Value) -> Result<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.trim().parse().ok())
        .ok_or_else(|| "Expected a whole number".into())
}
fn list(value: &Value) -> Result<&[Value]> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "Expected dice".into())
}
fn flag(value: &Value) -> Result<bool> {
    value.as_bool().ok_or_else(|| "Expected a condition".into())
}
fn bounded(n: Option<i64>) -> Result<Value> {
    n.map(Value::from)
        .ok_or_else(|| "Invalid check arithmetic".into())
}

impl Frame<'_> {
    fn rating(&self, name: &str) -> Option<i64> {
        self.rating_in(&self.data["sheet"], name)
    }
    fn rating_in(&self, sheet: &Value, name: &str) -> Option<i64> {
        let key = name.trim().to_lowercase();
        if key.is_empty() {
            return None;
        }
        let mut best = None;
        for source in &self.program.sources {
            let Some(table) = sheet[source].as_object() else {
                continue;
            };
            for (label, value) in table {
                let Ok(n) = number(value) else { continue };
                let name = label.trim().to_lowercase();
                if name == key {
                    return Some(n);
                }
                if !self.program.specialties.contains(source) {
                    continue;
                }
                if let Some((head, part)) = name.strip_suffix(')').and_then(|s| s.split_once('(')) {
                    let (head, part) = (head.trim(), part.trim());
                    if key == head || key == part || key == format!("{head} {part}") {
                        best = Some(best.map_or(n, |v: i64| v.max(n)));
                    }
                }
            }
        }
        self.program
            .aliases
            .get(&key)
            .and_then(|field| number(&sheet[field]).ok())
            .or(best)
    }
    fn bind(&mut self, steps: &[(String, Value)]) -> Result<()> {
        for (name, expr) in steps {
            if name.is_empty() || self.vars.contains_key(name) {
                return Err(format!("Duplicate check binding {name}"));
            }
            let value = self.eval(expr).map_err(|e| format!("{name}: {e}"))?;
            self.vars.insert(name.clone(), value);
        }
        Ok(())
    }
    fn eval(&mut self, node: &Value) -> Result<Value> {
        self.budget = self
            .budget
            .checked_sub(1)
            .ok_or("Check exceeded its expression budget")?;
        if let Some(name) = node.as_str().and_then(|s| s.strip_prefix('$')) {
            let value = if let Some(field) = name.strip_prefix("input.") {
                self.data["inputs"].get(field)
            } else if let Some(field) = name.strip_prefix("rule.") {
                self.data["rules"].get(field)
            } else {
                self.vars.get(name)
            };
            return value
                .cloned()
                .ok_or_else(|| format!("Unknown check binding {name}"));
        }
        if let Some(map) = node.as_object() {
            let mut result = json!({});
            for (key, expr) in map {
                result[key] = self.eval(expr)?;
            }
            return Ok(result);
        }
        let Some(items) = node.as_array() else {
            return Ok(node.clone());
        };
        let op = items
            .first()
            .and_then(Value::as_str)
            .ok_or("Missing check operation")?;
        let args = &items[1..];
        if op == "if" && args.len() == 3 {
            let yes = flag(&self.eval(&args[0])?)?;
            return self.eval(&args[if yes { 1 } else { 2 }]);
        }
        if op == "or_else" && args.len() == 2 {
            let v = self.eval(&args[0])?;
            return if v.is_null() {
                self.eval(&args[1])
            } else {
                Ok(v)
            };
        }
        let args = args
            .iter()
            .map(|a| self.eval(a))
            .collect::<Result<Vec<_>>>()?;
        match (op, args.as_slice()) {
            ("map_remainder", [values, divisor]) => {
                let divisor = number(divisor)?;
                Ok(Value::Array(
                    list(values)?
                        .iter()
                        .map(|v| bounded(number(v)?.checked_rem_euclid(divisor)))
                        .collect::<Result<_>>()?,
                ))
            }
            ("take", [values, count]) => {
                let n = usize::try_from(number(count)?).map_err(|_| "Invalid count")?;
                Ok(json!(list(values)?.get(..n).ok_or("Missing faces")?))
            }
            ("title_first", [name]) => {
                let mut letters = name.as_str().ok_or("Expected a name")?.trim().chars();
                Ok(json!(letters
                    .next()
                    .map(|c| c.to_uppercase().to_string() + letters.as_str())
                    .unwrap_or_default()))
            }
            ("contains", [values, key]) => Ok(json!(list(values)?.contains(key))),
            ("trim", [s]) => Ok(json!(s.as_str().unwrap_or("").trim())),
            ("field", [source]) => {
                Ok(self.data["sheet"][source.as_str().ok_or("Expected a sheet key")?].clone())
            }
            ("get", [table, key]) => Ok(table
                .get(key.as_str().ok_or("Expected a key")?)
                .cloned()
                .unwrap_or(Value::Null)),
            ("count_fields", [source, fields, cut]) => {
                let map = self.data["sheet"][source.as_str().ok_or("Expected a sheet section")?]
                    .as_object();
                let mut n = 0;
                for key in list(fields)? {
                    let label = key.as_str().ok_or("Expected a field name")?;
                    if let Some(v) = map.and_then(|m| {
                        m.get(label).or_else(|| {
                            m.iter()
                                .find(|(k, _)| k.trim().eq_ignore_ascii_case(label))
                                .map(|(_, v)| v)
                        })
                    }) {
                        if number(v).unwrap_or_default() >= number(cut)? {
                            n += 1;
                        }
                    }
                }
                Ok(json!(n))
            }
            ("ratings", [names]) => {
                let mut n = 0i64;
                for name in list(names)? {
                    n = n
                        .checked_add(
                            self.rating(name.as_str().ok_or("Expected a field name")?)
                                .unwrap_or(0),
                        )
                        .ok_or("Rating overflow")?;
                }
                Ok(json!(n))
            }
            ("split", [key, delimiter]) => {
                let key = key.as_str().ok_or("Expected a field")?;
                Ok(
                    match key.split_once(delimiter.as_str().ok_or("Expected a separator")?) {
                        Some((a, b)) => json!([a, b]),
                        None => Value::Null,
                    },
                )
            }
            ("deny", [reason]) => Err(reason.as_str().ok_or("Expected refusal reason")?.to_owned()),
            ("band", [rows, x, default]) => {
                let x = number(x)?;
                let mut found = None;
                for row in list(rows)? {
                    let mark = number(&row[0])?;
                    if mark <= x && found.is_none_or(|(old, _)| old < mark) {
                        found = Some((mark, row.get(1).ok_or("Missing band value")?));
                    }
                }
                Ok(found.map_or(default, |(_, v)| v).clone())
            }
            ("groups", [arr, min_width, min_height]) => {
                let mut counts = BTreeMap::new();
                let min_height = number(min_height)?;
                let min_width = number(min_width)?;
                for die in list(arr)? {
                    let n = number(die)?;
                    if n >= min_height {
                        *counts.entry(n).or_insert(0i64) += 1;
                    }
                }
                let mut groups = counts
                    .into_iter()
                    .filter(|(_, n)| *n >= min_width)
                    .map(|(height, width)| (width, height))
                    .collect::<Vec<_>>();
                groups.sort_unstable_by(|a, b| b.cmp(a));
                Ok(json!(groups))
            }
            ("frequency", [arr, key]) => Ok(json!(list(arr)?.iter().filter(|v| *v == key).count())),
            ("rating", [name]) => Ok(json!(
                self.rating(name.as_str().ok_or("Expected a field name")?)
            )),
            ("other_rating", [name]) => {
                let sheet = self
                    .data
                    .get("opposition")
                    .filter(|value| value.is_object())
                    .ok_or("Opposed check needs the other sheet")?;
                Ok(json!(self.rating_in(
                    sheet,
                    name.as_str().ok_or("Expected a field name")?
                )))
            }
            ("other_field", [source]) => {
                let sheet = self
                    .data
                    .get("opposition")
                    .filter(|value| value.is_object())
                    .ok_or("This action needs the other sheet")?;
                Ok(sheet[source.as_str().ok_or("Expected a sheet key")?].clone())
            }
            ("index_of", [values, key]) => Ok(json!(list(values)?
                .iter()
                .position(|value| value == key)
                .map(|index| index as i64)
                .unwrap_or(-1))),
            ("without_first", [values, key]) => {
                let mut kept = Vec::new();
                let mut removed = false;
                for value in list(values)? {
                    if !removed && value == key {
                        removed = true;
                        continue;
                    }
                    kept.push(value.clone());
                }
                Ok(Value::Array(kept))
            }
            ("require", [val]) if val.is_null() => Err(format!(
                "{} has no rating for {}",
                self.data["name"].as_str().unwrap_or("Actor"),
                self.data["inputs"]["ability"].as_str().unwrap_or("")
            )),
            ("require", [val]) => Ok(val.clone()),
            ("lower", [s]) => Ok(json!(s.as_str().unwrap_or("").to_lowercase())),
            ("int", [v]) => Ok(json!(number(v)?)),
            ("eq", [a, b]) => Ok(json!(a == b)),
            ("in", [v, rest @ ..]) => Ok(json!(rest.contains(v))),
            ("starts", [s, p]) => Ok(json!(s
                .as_str()
                .unwrap_or("")
                .starts_with(p.as_str().ok_or("Expected text")?))),
            ("gte", [a, b]) => Ok(json!(number(a)? >= number(b)?)),
            ("gt", [a, b]) => Ok(json!(number(a)? > number(b)?)),
            ("and", [a, b]) => Ok(json!(flag(a)? && flag(b)?)),
            ("or", [a, b]) => Ok(json!(flag(a)? || flag(b)?)),
            ("not", [a]) => Ok(json!(!flag(a)?)),
            ("add", [a, b]) => bounded(number(a)?.checked_add(number(b)?)),
            ("sub", [a, b]) => bounded(number(a)?.checked_sub(number(b)?)),
            ("mul", [a, b]) => bounded(number(a)?.checked_mul(number(b)?)),
            ("div", [a, b]) => bounded(number(a)?.checked_div_euclid(number(b)?)),
            ("max", [a, b]) => Ok(json!(number(a)?.max(number(b)?))),
            ("min", [a, b]) => Ok(json!(number(a)?.min(number(b)?))),
            ("at", [arr, i]) => list(arr)?
                .get(usize::try_from(number(i)?).map_err(|_| "Invalid position")?)
                .cloned()
                .ok_or_else(|| "Missing face".into()),
            ("length", [arr]) => Ok(json!(list(arr)?.len())),
            ("list", all) => Ok(json!(all)),
            ("offset", [arr, delta]) => Ok(Value::Array(
                list(arr)?
                    .iter()
                    .map(|v| bounded(number(v)?.checked_add(number(delta)?)))
                    .collect::<Result<_>>()?,
            )),
            ("keep_at_least", [arr, n]) => {
                let threshold = number(n)?;
                let mut values = vec![];
                for v in list(arr)? {
                    if number(v)? >= threshold {
                        values.push(v.clone());
                    }
                }
                Ok(Value::Array(values))
            }
            ("sum" | "highest" | "lowest", [arr]) => {
                let ns = list(arr)?.iter().map(number).collect::<Result<Vec<_>>>()?;
                bounded(match op {
                    "highest" => ns.into_iter().max(),
                    "lowest" => ns.into_iter().min(),
                    _ => ns.into_iter().try_fold(0i64, i64::checked_add),
                })
            }
            ("merge", [a, b]) => {
                let mut map = a.as_object().ok_or("Expected fields")?.clone();
                map.extend(b.as_object().ok_or("Expected fields")?.clone());
                Ok(Value::Object(map))
            }
            _ => Err(format!("Unknown operation or argument count for {op}")),
        }
    }
}

pub fn evaluate(request: &str) -> Result<String> {
    let input: Value = serde_json::from_str(request).map_err(|e| e.to_string())?;
    let plan: Program =
        serde_json::from_value(input["program"].clone()).map_err(|e| e.to_string())?;
    if plan.version != 1 {
        return Err("Unsupported check version".into());
    }
    let mut frame = Frame {
        program: &plan,
        data: &input,
        vars: BTreeMap::new(),
        budget: 4096,
    };
    frame.bind(&plan.setup)?;
    let mut draws = Vec::new();
    let mut zero_faces = Vec::new();
    let mut total = 0;
    let mut repeat = None;
    for draw in &plan.draws {
        if let Some(expr) = &draw.again {
            let threshold = frame.eval(expr)?;
            if !threshold.is_null() {
                if plan.draws.len() != 1 || draw.together {
                    return Err("Repeat a single pool".into());
                }
                repeat = Some(number(&threshold)?);
            }
        }
        let count = number(&frame.eval(&draw.count)?)?;
        let sides = number(&frame.eval(&draw.sides)?)?;
        if !(0..=100).contains(&count) || !(2..=1000).contains(&sides) || total + count > 100 {
            return Err("Invalid action dice".into());
        }
        total += count;
        if repeat.is_some_and(|n| !(2..=sides).contains(&n)) {
            return Err("Invalid repeat threshold".into());
        }
        if count > 0 {
            zero_faces.push(draw.zero_face);
            draws.push((count, sides, draw.together));
        }
    }
    if input["faces"].is_null() {
        return Ok(json!({"status":"waiting_roll","draws":draws}).to_string());
    }
    let faces = list(&input["faces"])?;
    if let Some(threshold) = repeat.filter(|_| total > 0) {
        let sides = draws[0].1;
        let mut left = total;
        for value in faces {
            let face = value.as_i64().ok_or("Invalid die face")?;
            if left <= 0 || !(1..=sides).contains(&face) {
                return Err("Invalid die face".into());
            }
            if face < threshold {
                left -= 1;
            }
        }
        if faces.len() + left as usize > 100 {
            return Err("Check exceeded its draw budget".into());
        }
        if left > 0 {
            return Ok(json!({"status":"waiting_roll","draws":[[left,sides,false]]}).to_string());
        }
    } else if faces.len() != total as usize {
        return Err("Wrong number of faces".into());
    }
    let mut supplied = faces.iter();
    for ((count, sides, _), zero) in draws.into_iter().zip(zero_faces) {
        for face in supplied.by_ref().take(count as usize) {
            if !face
                .as_i64()
                .is_some_and(|n| (zero && n == 0) || (1..=sides).contains(&n))
            {
                return Err("Invalid die face".into());
            }
        }
    }
    if frame
        .vars
        .insert("faces".into(), input["faces"].clone())
        .is_some()
    {
        return Err("Reserved faces binding".into());
    }
    frame.bind(&plan.resolve)?;
    let report = frame.eval(&plan.report)?;
    flag(&report["success"])?;
    for field in ["natural", "total", "modifier", "margin"] {
        report[field]
            .as_i64()
            .ok_or_else(|| format!("Expected numeric {field}"))?;
    }
    if !report["detail"].is_object()
        || !report["level"].is_string()
        || !list(&report["dice"])?.iter().all(Value::is_i64)
    {
        return Err("Invalid check result".into());
    }
    Ok(report.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeat_requires_exact_faces_and_bounds_recursive_draws() {
        let mut request = json!({"program":{"version":1,"setup":[],"resolve":[],
            "draws":[{"count":1,"sides":6,"again":6}],"report":{
            "success":true,"natural":1,"total":1,"modifier":0,"margin":0,
            "level":"ok","detail":{},"dice":"$faces"}}});
        for (faces, expected) in [(vec![6], "waiting_roll"), (vec![6, 1], "success")] {
            request["faces"] = json!(faces);
            assert!(evaluate(&request.to_string()).unwrap().contains(expected));
        }
        for faces in [vec![0], vec![7], vec![1, 1], vec![6; 100]] {
            request["faces"] = json!(faces);
            assert!(evaluate(&request.to_string()).is_err());
        }
    }

    #[test]
    fn other_rating_reads_the_opposition_sheet_and_refuses_a_missing_one() {
        let program = json!({
            "version": 1,
            "sources": ["skills"],
            "setup": [["theirs", ["require", ["other_rating", "$input.ability"]]]],
            "draws": [],
            "resolve": [],
            "report": {
                "success": true, "natural": 1, "total": "$theirs", "modifier": 0, "margin": 0,
                "level": "ok", "detail": {}, "dice": "$faces"
            }
        });
        let mut request = json!({
            "program": program,
            "rules": {},
            "sheet": {"skills": {"Notice": 10}},
            "opposition": {"skills": {"Notice": 40}},
            "name": "Ada",
            "inputs": {"ability": "Notice"},
            "faces": []
        });
        let report: Value = serde_json::from_str(&evaluate(&request.to_string()).unwrap()).unwrap();
        assert_eq!(report["total"], 40);
        request["opposition"] = Value::Null;
        assert!(evaluate(&request.to_string())
            .unwrap_err()
            .contains("Opposed check needs the other sheet"));
        request["opposition"] = json!({"skills": {"Notice": 40}});
        request["inputs"]["ability"] = json!("Missing");
        assert!(evaluate(&request.to_string()).is_err());
    }

    #[test]
    fn other_field_and_list_ops_read_authored_values() {
        let program = json!({
            "version": 1,
            "setup": [
                ["ac", ["other_field", "ac"]],
                ["boxes", ["without_first", ["list", 1, 2, 2], 2]],
                ["at", ["index_of", ["list", "hall", "yard"], "yard"]]
            ],
            "draws": [],
            "resolve": [],
            "report": {
                "success": true, "natural": 1, "total": "$ac", "modifier": 0, "margin": "$at",
                "level": "ok", "detail": {"boxes": "$boxes"}, "dice": "$faces"
            }
        });
        let request = json!({
            "program": program,
            "rules": {},
            "sheet": {},
            "opposition": {"ac": 13},
            "name": "Ada",
            "inputs": {},
            "faces": []
        });
        let report: Value = serde_json::from_str(&evaluate(&request.to_string()).unwrap()).unwrap();
        assert_eq!(report["total"], 13);
        assert_eq!(report["margin"], 1);
        assert_eq!(report["detail"]["boxes"], json!([1, 2]));
    }
}
