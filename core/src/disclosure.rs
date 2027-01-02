//! What a finished procedure may show the rest of the table.
//!
//! A receipt, the event log and the transcript reach every seat. An output that
//! was worked out from a hidden value gives that value away, so each output takes
//! the strictest visibility of anything it was derived from: the values it reads,
//! and the guards and branches that decided whether it was written at all.

use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// Everyone, the acting seat, or the GM alone. Larger is stricter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Seen {
    #[default]
    Table,
    Actor,
    Gm,
}

fn declared(row: Option<&Value>, others: bool) -> Seen {
    match row
        .and_then(|row| row.get("visibility"))
        .and_then(Value::as_str)
    {
        Some("gm") => Seen::Gm,
        // The acting seat may know its own value, not the one it is aimed at.
        Some("owner" | "selected") if others => Seen::Gm,
        Some("owner" | "selected") => Seen::Actor,
        _ => Seen::Table,
    }
}

struct Flow<'a> {
    document: &'a Value,
    open: Vec<String>,
    /// An authored comparison is a contest. The seat that called it learns how it
    /// went, even against another seat's private value. Nobody else does.
    contest: bool,
}

#[derive(Default)]
struct Shown {
    outputs: HashMap<String, Seen>,
    dice: Seen,
}

type Names = HashMap<String, Seen>;

impl<'a> Flow<'a> {
    fn row(&self, section: &str, id: &str) -> Option<&'a Value> {
        self.document
            .get(section)?
            .as_array()?
            .iter()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
    }

    fn named(&self, text: &str, names: &Names) -> Seen {
        let (aimed, name) = match text.strip_prefix("aim.") {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        for (prefix, section) in [
            ("resource.", "resources"),
            ("zone.", "zones"),
            ("track.", "tracks"),
        ] {
            if let Some(id) = name.strip_prefix(prefix) {
                return declared(self.row(section, id), aimed && !self.contest);
            }
        }
        if let Some(id) = name.strip_prefix("derived.") {
            let parts = crate::modifiers::rests_on(self.document, id);
            return (parts.iter().map(|part| self.rests(part, aimed)).max()).unwrap_or_default();
        }
        let name = ["value.", "input.", "parent."]
            .iter()
            .find_map(|prefix| name.strip_prefix(prefix))
            .unwrap_or(name);
        names.get(name).copied().unwrap_or_default()
    }

    /// How private the balances are that a worked out value reads.
    fn rests(&self, node: &Value, aimed: bool) -> Seen {
        let inner = match node {
            Value::String(text) if !text.starts_with("derived.") => {
                let start = if aimed { "aim." } else { "" };
                return self.named(&format!("{start}{text}"), &Names::new());
            }
            Value::Array(rows) => rows.iter().map(|row| self.rests(row, aimed)).max(),
            Value::Object(map) => {
                let parts = map.values().map(|row| self.rests(row, aimed)).max();
                Some(parts.unwrap_or_default().max(self.pot(node)))
            }
            _ => None,
        };
        inner.unwrap_or_default()
    }

    /// What a pot holds is open to the table, except what only the GM sees of it.
    fn pot(&self, node: &Value) -> Seen {
        fn put_in(node: &Value, pot: &str, found: &mut Vec<String>) {
            if node["op"] == "pot" && node["pot"] == pot {
                found.extend(node["resource"].as_str().map(str::to_string));
            }
            match node {
                Value::Array(rows) => rows.iter().for_each(|row| put_in(row, pot, found)),
                Value::Object(map) => map.values().for_each(|row| put_in(row, pot, found)),
                _ => {}
            }
        }
        let Some(pot) = node["pot"]
            .as_str()
            .filter(|_| node["op"].is_null() && node["locked"] != true)
        else {
            return Seen::Table;
        };
        let mut held = Vec::new();
        match node["resource"].as_str() {
            Some(resource) => held.push(resource.to_string()),
            None => put_in(&self.document["procedures"], pot, &mut held),
        }
        let gm = |id: &String| declared(self.row("resources", id), false) == Seen::Gm;
        if held.iter().any(gm) {
            Seen::Gm
        } else {
            Seen::Table
        }
    }

    /// How private the numbers are that a step hands out or uses up.
    fn provided(&self, step: &Value) -> Seen {
        let rows = ["takes", "gives"].map(|key| step[key].as_array());
        let rows = rows.into_iter().flatten().flatten();
        let seen = rows.map(|row| {
            let id = row["resource"].as_str().unwrap_or("");
            declared(self.row("resources", id), false)
        });
        seen.max().unwrap_or_default()
    }

    /// The strictest value mentioned anywhere under this node, nested steps aside.
    fn mentions(&self, node: &Value, names: &Names) -> Seen {
        match node {
            Value::String(text) => self.named(text, names),
            Value::Array(rows) if is_steps(rows) => Seen::Table,
            Value::Array(rows) => self.strictest(rows.iter(), names),
            Value::Object(map) => self.strictest(map.values(), names).max(self.pot(node)),
            _ => Seen::Table,
        }
    }

    fn strictest<'v>(&self, nodes: impl Iterator<Item = &'v Value>, names: &Names) -> Seen {
        nodes
            .map(|node| self.mentions(node, names))
            .max()
            .unwrap_or_default()
    }

    fn steps(&mut self, steps: &[Value], outer: Seen, names: &mut Names, dice: &mut Seen) {
        // A step can only end the procedure early, or write under its own guard.
        // Either way what follows in this block depends on what guarded it.
        let mut control = outer;
        for step in steps {
            let Some(map) = step.as_object() else {
                continue;
            };
            let op = map.get("op").and_then(Value::as_str).unwrap_or("");
            let guard = control.max(
                map.get("when")
                    .map_or(Seen::Table, |when| self.mentions(when, names)),
            );
            self.contest = op == "compare";
            let read = self.mentions(step, names);
            self.contest = false;
            let mut level = guard.max(read).max(declared(Some(step), false));
            if op == "provide" {
                level = level.max(self.provided(step));
                // It looks at everybody's own number, so it is not one player's.
                if level == Seen::Actor {
                    level = Seen::Gm;
                }
                if let Some(name) = step["as"].as_str() {
                    raise(names, &crate::economy::short(name), level);
                }
            }
            if matches!(op, "draw" | "search" | "token_draw")
                || (op == "reveal" && map.get("reveal") == Some(&Value::Bool(false)))
                || (map.contains_key("participant") && !map.contains_key("visibility"))
            {
                level = level.max(Seen::Actor);
            }
            if op == "call" {
                let called = self.procedure(map.get("procedure").and_then(Value::as_str));
                *dice = (*dice).max(called.dice);
                let prefix = map.get("as").and_then(Value::as_str);
                for (name, seen) in called.outputs {
                    let seen = seen.max(level);
                    if let Some(prefix) = prefix {
                        raise(names, &format!("{prefix}.{name}"), seen);
                        raise(names, prefix, seen);
                    }
                    raise(names, &name, seen);
                }
            }
            if matches!(op, "roll" | "reroll" | "contest") {
                *dice = (*dice).max(level);
            }
            for key in ["as", "name", "roll"] {
                if let Some(name) = map.get(key).and_then(Value::as_str) {
                    raise(names, name, level);
                }
            }
            for value in map.values() {
                nested(value, &mut |inner| self.steps(inner, level, names, dice));
            }
            if op == "end" || op == "cancel" {
                control = control.max(guard);
            }
        }
    }

    fn procedure(&mut self, id: Option<&str>) -> Shown {
        let Some(row) = id.and_then(|id| self.row("procedures", id)) else {
            return Shown::default();
        };
        let id = id.unwrap_or_default().to_string();
        let declared_outputs = || {
            row.get("outputs")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|out| Some((out.get("name")?.as_str()?.to_string(), out)))
        };
        if self.open.contains(&id) {
            // A procedure that calls itself is not worked out here. Keep it hidden.
            return Shown {
                outputs: declared_outputs()
                    .map(|(name, _)| (name, Seen::Gm))
                    .collect(),
                dice: Seen::Table,
            };
        }
        self.open.push(id);
        let mut names = Names::new();
        for section in ["inputs", "reads"] {
            for input in row
                .get(section)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(name) = input.get("name").and_then(Value::as_str) {
                    names.insert(name.into(), declared(Some(input), false));
                }
            }
        }
        let empty = Vec::new();
        let steps = row.get("steps").and_then(Value::as_array).unwrap_or(&empty);
        let mut dice = Seen::Table;
        // A repeat can read a name a later step wrote. Levels only rise, so this settles.
        loop {
            let before = names.clone();
            self.steps(steps, Seen::Table, &mut names, &mut dice);
            if names == before {
                break;
            }
        }
        self.open.pop();
        Shown {
            outputs: declared_outputs()
                .map(|(name, out)| {
                    let seen = names.get(&name).copied().unwrap_or_default();
                    (name, seen.max(declared(Some(out), false)))
                })
                .collect(),
            dice,
        }
    }
}

fn raise(names: &mut Names, name: &str, seen: Seen) {
    let held = names.entry(name.into()).or_default();
    *held = (*held).max(seen);
}

fn is_steps(rows: &[Value]) -> bool {
    rows.first().is_some_and(|row| row.get("op").is_some())
}

fn nested(node: &Value, visit: &mut impl FnMut(&[Value])) {
    match node {
        Value::Array(rows) if is_steps(rows) => visit(rows),
        Value::Array(rows) => rows.iter().for_each(|row| nested(row, visit)),
        Value::Object(map) => map.values().for_each(|row| nested(row, visit)),
        _ => {}
    }
}

/// Whether a worked out number rests on something only the GM sees.
pub(crate) fn derived_for_the_gm(document: &Value, id: &str) -> bool {
    let flow = Flow {
        document,
        open: vec![],
        contest: false,
    };
    flow.named(&format!("derived.{id}"), &Names::new()) == Seen::Gm
}

/// Whether looking ahead through a procedure would go by something its player may
/// not know. The search ends at a step that it may not look into, so what comes
/// after one does not count.
pub(crate) fn ahead_of_secrets(document: &Value, procedure: &Value) -> bool {
    fn told(flow: &Flow, node: &Value, depth: usize) -> Seen {
        match node {
            Value::String(text) => flow.named(text, &Names::new()),
            Value::Array(rows) if is_steps(rows) => {
                let clear = |step: &&Value| {
                    let op = step["op"].as_str().unwrap_or("");
                    crate::whole::CLEAR.contains(&op)
                };
                let seen = rows.iter().take_while(clear);
                seen.map(|step| told(flow, step, depth))
                    .max()
                    .unwrap_or_default()
            }
            Value::Array(rows) => {
                let seen = rows.iter().map(|row| told(flow, row, depth));
                seen.max().unwrap_or_default()
            }
            Value::Object(map) => {
                let own = |section: &str, key: &str| {
                    declared(
                        node[key].as_str().and_then(|id| flow.row(section, id)),
                        false,
                    )
                };
                let called = flow.row("procedures", node["procedure"].as_str().unwrap_or(""));
                let called = called.filter(|_| node["op"] == "call" && depth < 8);
                let called = called.map(|row| told(flow, &row["steps"], depth + 1));
                let parts = map.values().map(|row| told(flow, row, depth));
                let parts = parts.max().unwrap_or_default().max(flow.pot(node));
                parts
                    .max(own("resources", "resource"))
                    .max(own("tracks", "track"))
                    .max(called.unwrap_or_default())
            }
            _ => Seen::Table,
        }
    }
    let flow = Flow {
        document,
        open: vec![],
        contest: false,
    };
    told(&flow, &procedure["steps"], 0) == Seen::Gm
}

/// Whether everything a step reads and changes is open to the whole table.
pub(crate) fn in_the_open(document: &Value, step: &Value) -> bool {
    fn open(flow: &Flow, node: &Value) -> bool {
        match node {
            Value::Array(rows) => rows.iter().all(|row| open(flow, row)),
            Value::Object(map) => {
                // A name that an earlier step made can hold anything.
                let known = ["resource.", "track.", "derived.", "value."];
                let named = |name: &str| known.iter().any(|sort| name.starts_with(sort));
                let made = map.contains_key("read")
                    || node["ref"].as_str().is_some_and(|name| !named(name));
                let own = |section: &str, key: &str| {
                    declared(
                        node[key].as_str().and_then(|id| flow.row(section, id)),
                        false,
                    )
                };
                let own = own("resources", "resource").max(own("tracks", "track"));
                !made && own == Seen::Table && map.values().all(|row| open(flow, row))
            }
            Value::String(text) => flow.named(text, &Names::new()) == Seen::Table,
            _ => true,
        }
    }
    let flow = Flow {
        document,
        open: vec![],
        contest: false,
    };
    flow.pot(step) == Seen::Table && open(&flow, step)
}

/// Whether the whole table may see the dice a procedure throws.
pub(crate) fn open_dice(document: &Value, procedure: &str) -> bool {
    let mut flow = Flow {
        document,
        open: Vec::new(),
        contest: false,
    };
    flow.procedure(Some(procedure)).dice == Seen::Table
}

/// Split a finished procedure's outputs into those the whole table may see and
/// those only the acting seat may. Anything stricter is left out of both.
pub fn split(request: &str) -> Result<String, String> {
    let request: Value = serde_json::from_str(request).map_err(|e| e.to_string())?;
    let mut flow = Flow {
        document: &request["document"],
        open: Vec::new(),
        contest: false,
    };
    let shown = flow.procedure(request["procedure"].as_str());
    let mut table = Map::new();
    let mut actor = Map::new();
    for (name, value) in request["outputs"].as_object().into_iter().flatten() {
        match shown.outputs.get(name).copied().unwrap_or(Seen::Gm) {
            Seen::Table => table.insert(name.clone(), value.clone()),
            Seen::Actor => actor.insert(name.clone(), value.clone()),
            Seen::Gm => None,
        };
    }
    Ok(json!({"table": table, "actor": actor, "dice": shown.dice == Seen::Table}).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(steps: Value, names: &[&str]) -> Value {
        let outputs: Vec<_> = names.iter().map(|name| json!({"name": name})).collect();
        let values: Map<String, Value> = names
            .iter()
            .map(|name| (name.to_string(), json!(7)))
            .collect();
        let request = json!({
            "document": {
                "resources": [
                    {"id": "open"}, {"id": "mine", "visibility": "owner"},
                    {"id": "secret", "visibility": "gm"}
                ],
                "zones": [{"id": "hand", "owner": "personal", "visibility": "owner"}],
                "procedures": [
                    {"id": "play", "outputs": outputs, "steps": steps},
                    {"id": "helper", "outputs": [{"name": "kept"}], "steps": [
                        {"op": "set", "name": "kept", "value": {"ref": "resource.secret"}}
                    ]}
                ]
            },
            "procedure": "play", "outputs": values
        });
        serde_json::from_str(&split(&request.to_string()).unwrap()).unwrap()
    }

    #[test]
    fn a_comparison_is_as_hidden_as_what_it_reads() {
        for (left, right, table, actor) in [
            ("resource.open", "resource.open", true, false),
            ("resource.open", "resource.mine", false, true),
            ("zone.hand", "resource.open", false, true),
            ("aim.resource.mine", "resource.open", false, true),
            ("resource.open", "aim.zone.hand", false, true),
            ("resource.secret", "resource.open", false, false),
        ] {
            let split = seen(
                json!([{"op": "compare", "as": "margin", "left": {"ref": left}, "right": {"ref": right}}]),
                &["margin"],
            );
            assert_eq!(
                split["table"].get("margin").is_some(),
                table,
                "{left} {right}"
            );
            assert_eq!(
                split["actor"].get("margin").is_some(),
                actor,
                "{left} {right}"
            );
        }
    }

    #[test]
    fn copying_another_seats_private_value_shows_it_to_nobody() {
        let split = seen(
            json!([{"op": "set", "name": "peek", "value": {"ref": "aim.resource.mine"}}]),
            &["peek"],
        );
        assert_eq!(split["table"], json!({}));
        assert_eq!(split["actor"], json!({}));
    }

    #[test]
    fn who_went_short_is_as_hidden_as_what_ran_out_or_was_asked_for() {
        for (uses, asks, table) in [
            ("open", "open", true),
            ("secret", "open", false),
            ("mine", "open", false),
            ("open", "mine", false),
        ] {
            let times = json!({"item": format!("resource.{asks}")});
            let split = seen(
                json!([{"op": "provide", "as": "fed", "from": "everyone", "times": times,
                    "takes": [{"resource": uses, "amount": {"lit": 1}}]}]),
                &["fed", "fed.short"],
            );
            let shown = split["table"].as_object().unwrap().len();
            assert_eq!(shown, if table { 2 } else { 0 }, "{uses} {asks}");
            assert_eq!(split["actor"], json!({}), "{uses} {asks}");
        }
    }

    #[test]
    fn a_hidden_value_stays_hidden_through_arithmetic_guards_and_calls() {
        let split = seen(
            json!([
                {"op": "set", "name": "copy", "value": {"calc": "add", "of": [{"ref": "resource.secret"}, {"lit": 1}]}},
                {"op": "set", "name": "again", "value": {"ref": "value.copy"}},
                {"op": "branch", "if": {"calc": "gt", "of": [{"ref": "resource.secret"}, {"lit": 3}]},
                 "then": [{"op": "set", "name": "bit", "value": {"lit": 1}}]},
                {"op": "call", "procedure": "helper", "as": "got"},
                {"op": "set", "name": "after", "value": {"ref": "value.got.kept"}},
                {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6},
                {"op": "set", "name": "face", "value": {"read": "die", "reading": "sum"}}
            ]),
            &["again", "bit", "after", "face"],
        );
        assert_eq!(split["table"], json!({"face": 7}));
        assert_eq!(split["actor"], json!({}));
        assert_eq!(split["dice"], json!(true));
    }

    #[test]
    fn a_private_roll_does_not_show_its_dice() {
        let split = seen(
            json!([{"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "visibility": "gm"},
                   {"op": "set", "name": "face", "value": {"read": "die", "reading": "sum"}}]),
            &["face"],
        );
        assert_eq!(split["dice"], json!(false));
        assert_eq!(split["table"], json!({}));
    }

    #[test]
    fn a_contest_thrown_with_a_hidden_number_does_not_show_its_dice() {
        for (bonus, open) in [("resource.open", true), ("resource.secret", false)] {
            let split = seen(
                json!([{"op": "contest", "as": "best", "bonus": {"ref": bonus}}]),
                &["best"],
            );
            assert_eq!(split["dice"], json!(open), "{bonus}");
        }
    }

    #[test]
    fn a_pot_is_as_hidden_as_what_was_put_in_it() {
        let put = |resource: &str| json!({"op": "pot", "pot": "bank", "resource": resource});
        let book = |resource: &str, read: Value| {
            json!({
                "resources": [{"id": "open"}, {"id": "secret", "visibility": "gm"}],
                "procedures": [{"id": "play", "steps": [put("open"), put(resource)]}],
                "derived": [{"id": "sum", "base": read}]
            })
        };
        let (whole, part) = (
            json!({"pot": "bank"}),
            json!({"pot": "bank", "resource": "open"}),
        );
        assert!(!derived_for_the_gm(&book("open", whole.clone()), "sum"));
        assert!(derived_for_the_gm(&book("secret", whole), "sum"));
        assert!(!derived_for_the_gm(&book("secret", part), "sum"));
    }
}
