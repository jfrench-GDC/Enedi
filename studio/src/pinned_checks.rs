//! The standalone check that is pinned when a table opens. This is the v1
//! `enedi_core::checks` program, not the named check step in a procedure.

use std::collections::{BTreeMap, BTreeSet};

use rune::{El, TextEdit, col};
use rune_kit::{Button, ButtonVariant, Field, Kit, TextInput};
use serde_json::{Value, json};

use crate::model::{Book, Studio};
use crate::{paper, pickers, shell};

pub(crate) const KEY: &str = "pinned_check";

const INPUTS: &[(&str, &str, Kind)] = &[
    ("ability", "Selected ability", Kind::Text),
    ("difficulty", "Difficulty name", Kind::Any),
    ("dc", "Table's target number", Kind::Any),
    ("bonus", "Bonus", Kind::Number),
    ("penalty", "Penalty", Kind::Number),
    ("spend", "Spend", Kind::Number),
    ("invokes", "Invocations", Kind::Number),
    ("pool", "Requested dice", Kind::Any),
    ("position", "Position", Kind::Text),
    ("effect", "Effect", Kind::Text),
    ("focus", "Focus", Kind::Condition),
    ("purpose", "Purpose", Kind::Any),
    ("footing_changed", "Footing changed", Kind::Condition),
    ("target_rank", "Target rank", Kind::Any),
    ("versus", "Opposition", Kind::Any),
    ("standalone", "Standalone check", Kind::Condition),
    ("opacity", "Opacity", Kind::Any),
    ("harm_level", "Harm level", Kind::Number),
    ("hunger", "Hunger", Kind::Number),
    ("power", "Power", Kind::Number),
    ("kept", "Retained results", Kind::Number),
    ("stuff", "Leftover points", Kind::Any),
];

const SECTIONS: &[(&str, &str)] = &[
    ("fields", "Sheet fields"),
    ("tracks", "Sheet tracks"),
    ("skills", "Skills"),
    ("characteristics", "Characteristics"),
    ("actions", "Actions"),
    ("attributes", "Attributes"),
    ("stats", "Stats"),
    ("effort", "Effort"),
    ("modifiers", "Modifiers"),
    ("proficiency", "Proficiency"),
    ("pools", "Pools"),
    ("ranks", "Ranks"),
    ("investigative", "Investigative abilities"),
    ("general", "General abilities"),
    ("abilities", "Abilities"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Any,
    Number,
    Text,
    Condition,
    List,
    Map,
    Missing,
    Refusal,
}

use Kind::{Any, Condition, List, Map, Missing, Number, Refusal, Text};

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Any => "a value",
            Number => "a whole number",
            Text => "text",
            Condition => "a yes/no result",
            List => "a list",
            Map => "a group of named values",
            Missing => "no value",
            Refusal => "a refusal",
        }
    }

    fn accepts(self, actual: Self) -> bool {
        self == actual || matches!(self, Any) || matches!(actual, Any | Refusal)
    }
}

struct Operation {
    key: &'static str,
    label: &'static str,
    args: &'static [(&'static str, Kind)],
    extra: Option<(&'static str, Kind)>,
    output: Kind,
}

macro_rules! op {
    ($key:literal, $label:literal, $output:ident; $($arg:literal : $kind:ident),* $(; $more:literal : $extra:ident)?) => {
        Operation {
            key: $key, label: $label, output: $output, args: &[$(($arg, $kind)),*],
            extra: op!(@extra $($more : $extra)?),
        }
    };
    (@extra) => { None };
    (@extra $label:literal : $kind:ident) => { Some(($label, $kind)) };
}

// These are the evaluator's operations and argument shapes, with author-facing
// labels. Number-taking ops can also parse text at runtime; choose Convert to
// number explicitly when a reference may supply text.
const OPERATIONS: &[Operation] = &[
    op!("add", "Add", Number; "First number": Number, "Second number": Number),
    op!("sub", "Subtract", Number; "From": Number, "Subtract": Number),
    op!("mul", "Multiply", Number; "First number": Number, "Second number": Number),
    op!("div", "Divide to a whole number", Number; "Number": Number, "Divisor": Number),
    op!("max", "Greater of two numbers", Number; "First number": Number, "Second number": Number),
    op!("min", "Lesser of two numbers", Number; "First number": Number, "Second number": Number),
    op!("int", "Convert to whole number", Number; "Value": Any),
    op!("sum", "Sum of a list", Number; "Numbers": List),
    op!("highest", "Highest in a list", Number; "Numbers": List),
    op!("lowest", "Lowest in a list", Number; "Numbers": List),
    op!("eq", "Are equal", Condition; "First value": Any, "Second value": Any),
    op!("gte", "Is at least", Condition; "Number": Number, "Minimum": Number),
    op!("gt", "Is greater than", Condition; "Number": Number, "Threshold": Number),
    op!("and", "Both conditions hold", Condition; "First condition": Condition, "Second condition": Condition),
    op!("or", "Either condition holds", Condition; "First condition": Condition, "Second condition": Condition),
    op!("not", "Reverse a condition", Condition; "Condition": Condition),
    op!("if", "Choose by condition", Any; "Condition": Condition, "When yes": Any, "When no": Any),
    op!("or_else", "Use a fallback when absent", Any; "Preferred value": Any, "Fallback": Any),
    op!("require", "Require a value", Any; "Required value": Any),
    op!("deny", "Refuse the check", Refusal; "Reason shown to the table": Text),
    op!("field", "Read the acting sheet", Any; "Sheet field or section": Text),
    op!("other_field", "Read the opposing sheet", Any; "Sheet field or section": Text),
    op!("rating", "Look up the acting rating", Any; "Ability name": Text),
    op!("other_rating", "Look up the opposing rating", Any; "Ability name": Text),
    op!("ratings", "Sum the acting ratings", Number; "Ability names": List),
    op!("count_fields", "Count sheet ratings at or above a number", Number; "Sheet section": Text, "Ability names": List, "Minimum": Number),
    op!("get", "Look up a named value", Any; "Named values": Map, "Name": Text),
    op!("contains", "List contains a value", Condition; "List": List, "Value": Any),
    op!("in", "Matches any of these values", Condition; "Value to match": Any; "Possible match": Any),
    op!("at", "Read a list entry (starts at 0)", Any; "List": List, "Position": Number),
    op!("index_of", "Find a list position (starts at 0)", Number; "List": List, "Value": Any),
    op!("without_first", "Remove first match", List; "List": List, "Value": Any),
    op!("length", "Count list entries", Number; "List": List),
    op!("frequency", "Count matching entries", Number; "List": List, "Value": Any),
    op!("list", "Make a list", List; ; "Entry": Any),
    op!("take", "Keep the first entries", List; "List": List, "How many": Number),
    op!("offset", "Add to every entry", List; "Numbers": List, "Amount": Number),
    op!("map_remainder", "Remainder of each entry", List; "Numbers": List, "Divisor": Number),
    op!("keep_at_least", "Keep entries at or above", List; "Numbers": List, "Minimum": Number),
    op!("groups", "Find matching sets of dice", List; "Dice": List, "Smallest set": Number, "Lowest face": Number),
    op!("band", "Look up a threshold band", Any; "Threshold and result pairs": List, "Number": Number, "Fallback": Any),
    op!("merge", "Combine named values", Map; "First group": Map, "Second group (wins ties)": Map),
    op!("trim", "Trim spaces", Text; "Text": Text),
    op!("lower", "Use lowercase", Text; "Text": Text),
    op!("title_first", "Capitalize the first letter", Text; "Text": Text),
    op!("starts", "Starts with text", Condition; "Text": Text, "Start": Text),
    op!("split", "Split at the first separator", Any; "Text": Text, "Separator": Text),
];

const REPORT: &[(&str, &str, Kind)] = &[
    ("success", "Succeeded", Condition),
    ("natural", "Unmodified result", Number),
    ("total", "Final result", Number),
    ("modifier", "Modifier", Number),
    ("difficulty", "Difficulty", Any),
    ("margin", "Margin", Number),
    ("dice", "Dice shown", List),
    ("level", "Outcome label", Text),
    ("detail", "Additional result details", Map),
];

fn operation(key: &str) -> Option<&'static Operation> {
    OPERATIONS.iter().find(|op| op.key == key)
}

fn report_field(key: &str) -> Option<(&'static str, Kind)> {
    REPORT
        .iter()
        .find_map(|&(id, name, kind)| (id == key).then_some((name, kind)))
}

fn rule_value(key: &str) -> bool {
    !matches!(key, KEY | "procedures" | "catalogue")
}

fn default_expr(kind: Kind) -> Value {
    match kind {
        Number => json!(0),
        Text => json!(""),
        Condition => json!(false),
        List => json!(["list"]),
        Map => json!({}),
        Any | Missing | Refusal => Value::Null,
    }
}

fn starter() -> Value {
    json!({
        "version": 1,
        "setup": [["target", 4]],
        "draws": [{"count": 1, "sides": 6}],
        "resolve": [["rolled", ["sum", "$faces"]], ["margin", ["sub", "$rolled", "$target"]]],
        "report": {
            "success": ["gte", "$margin", 0], "natural": "$rolled", "total": "$rolled",
            "modifier": 0, "difficulty": "$target", "margin": "$margin", "dice": "$faces",
            "level": ["if", ["gte", "$margin", 0], "Success", "Miss"], "detail": {}
        }
    })
}

fn friendly(key: &str) -> String {
    let words = key.replace(['_', '-'], " ");
    let mut chars = words.chars();
    chars.next().map_or_else(String::new, |c| {
        c.to_uppercase().collect::<String>() + chars.as_str()
    })
}

fn reference_label(key: &str) -> String {
    match key {
        "$faces" => "Rolled faces".into(),
        _ => {
            if let Some(name) = key.strip_prefix("$input.") {
                return INPUTS.iter().find(|row| row.0 == name).map_or_else(
                    || "Missing check input".into(),
                    |row| format!("Check input · {}", row.1),
                );
            }
            if let Some(name) = key.strip_prefix("$rule.") {
                return format!("Engine value · {}", friendly(name));
            }
            format!("Calculation · {}", friendly(key.trim_start_matches('$')))
        }
    }
}

fn kind_of_literal(value: &Value) -> Kind {
    match value {
        Value::Null => Missing,
        Value::Bool(_) => Condition,
        Value::Number(_) if value.is_i64() => Number,
        Value::String(_) => Text,
        Value::Array(_) => List,
        Value::Object(_) => Map,
        _ => Any,
    }
}

type Bindings = BTreeMap<String, Kind>;

fn external_refs(mechanics: &BTreeMap<String, Value>) -> Bindings {
    INPUTS
        .iter()
        .map(|&(id, _, kind)| (format!("$input.{id}"), kind))
        .chain(
            mechanics
                .iter()
                .filter(|(key, _)| rule_value(key))
                .map(|(key, value)| (format!("$rule.{key}"), kind_of_literal(value))),
        )
        .collect()
}

fn check_expr(
    expr: &Value,
    expected: Kind,
    refs: &Bindings,
    place: &str,
    issues: &mut Vec<String>,
) -> Kind {
    let mut kind = kind_of_literal(expr);
    if let Some(name) = expr.as_str().filter(|text| text.starts_with('$')) {
        kind = refs.get(name).copied().unwrap_or_else(|| {
            issues.push(format!(
                "{place}: choose an available input, engine value, or earlier calculation."
            ));
            Any
        });
    } else if let Some(args) = expr.as_array() {
        if let Some(op) = args.first().and_then(Value::as_str).and_then(operation) {
            let args = &args[1..];
            if args.len() < op.args.len() || (op.extra.is_none() && args.len() != op.args.len()) {
                issues.push(format!("{place}: {} has the wrong number of inputs. Choose the calculation again to rebuild its inputs.", op.label));
            }
            let kinds: Vec<_> = args
                .iter()
                .enumerate()
                .map(|(i, arg)| {
                    let (label, expect) = op
                        .args
                        .get(i)
                        .copied()
                        .or(op.extra)
                        .unwrap_or(("Extra input", Any));
                    let expect = if (op.key == "if" && i > 0) || (op.key == "or_else" && i == 1) {
                        expected
                    } else {
                        expect
                    };
                    check_expr(arg, expect, refs, &format!("{place} › {label}"), issues)
                })
                .collect();
            kind = match kinds.as_slice() {
                [_, yes, no] if op.key == "if" && yes == no => *yes,
                [value, fallback]
                    if op.key == "or_else" && (value == fallback || *value == Missing) =>
                {
                    *fallback
                }
                [value] if op.key == "require" && *value != Missing => *value,
                _ => op.output,
            };
            if matches!(op.key, "div" | "map_remainder")
                && args.get(1).and_then(Value::as_i64) == Some(0)
            {
                issues.push(format!("{place}: change the divisor to a nonzero number."));
            }
        } else {
            issues.push(format!("{place}: choose a supported calculation."));
            kind = Any;
        }
    } else if let Some(fields) = expr.as_object() {
        for (key, value) in fields {
            check_expr(
                value,
                Any,
                refs,
                &format!("{place} › {}", friendly(key)),
                issues,
            );
        }
    } else if expr.is_number() && !expr.is_i64() {
        issues.push(format!("{place}: use a whole number."));
    }
    if !expected.accepts(kind) {
        issues.push(format!("{place}: choose {}.", expected.label()));
    }
    kind
}

fn binding_name_valid(name: &str) -> bool {
    !name.trim().is_empty()
        && name != "faces"
        && !name.starts_with("input.")
        && !name.starts_with("rule.")
        && !name.starts_with('$')
}

fn binding(row: &Value) -> Option<(&str, &Value)> {
    let row = row.as_array()?;
    (row.len() == 2).then_some((row.first()?.as_str()?, row.get(1)?))
}

fn bind(program: &Value, section: &str, refs: &mut Bindings, issues: &mut Vec<String>) {
    let label = if section == "setup" {
        "Before rolling"
    } else {
        "After rolling"
    };
    let Some(rows) = program[section].as_array() else {
        issues.push(format!("{label}: restore the calculation list."));
        return;
    };
    for (i, row) in rows.iter().enumerate() {
        let Some((name, expr)) = binding(row) else {
            issues.push(format!(
                "{label} › Calculation {}: remove the malformed row.",
                i + 1
            ));
            continue;
        };
        let place = format!("{label} › {}", friendly(name));
        let kind = check_expr(expr, Any, refs, &place, issues);
        if !binding_name_valid(name) || refs.contains_key(&format!("${name}")) {
            issues.push(format!("{place}: give this calculation a distinct name."));
        } else {
            refs.insert(format!("${name}"), kind);
        }
    }
}

fn validate(program: &Value, mut refs: Bindings) -> Vec<String> {
    let mut issues = Vec::new();
    let Some(fields) = program.as_object() else {
        return vec!["The pinned check is not a program. Restore or replace it.".into()];
    };
    if program["version"].as_u64() != Some(1) {
        return vec!["This pinned check uses a format Studio cannot edit.".into()];
    }
    if fields.keys().any(|key| {
        !matches!(
            key.as_str(),
            "version"
                | "sources"
                | "specialties"
                | "aliases"
                | "setup"
                | "draws"
                | "resolve"
                | "report"
        )
    }) {
        issues.push(
            "This pinned check has unsupported settings. Restore it from a supported version."
                .into(),
        );
    }
    for (key, label) in [
        ("sources", "Rating sections"),
        ("specialties", "Specialty sections"),
    ] {
        if fields.get(key).is_some_and(|value| {
            !value
                .as_array()
                .is_some_and(|rows| rows.iter().all(Value::is_string))
        }) {
            issues.push(format!("{label}: choose sheet sections."));
        }
    }
    if fields.get("aliases").is_some_and(|value| {
        !value
            .as_object()
            .is_some_and(|rows| rows.values().all(Value::is_string))
    }) {
        issues.push("Rating aliases: choose a sheet field for each alias.".into());
    }

    bind(program, "setup", &mut refs, &mut issues);
    if let Some(draws) = program["draws"].as_array() {
        let mut literal_total = 0i64;
        for (i, draw) in draws.iter().enumerate() {
            let place = format!("Dice group {}", i + 1);
            if !draw.as_object().is_some_and(|row| {
                row.keys().all(|key| {
                    matches!(
                        key.as_str(),
                        "count" | "sides" | "again" | "together" | "zero_face"
                    )
                }) && ["together", "zero_face"]
                    .iter()
                    .all(|key| row.get(*key).is_none_or(Value::is_boolean))
            }) {
                issues.push(format!(
                    "{place}: remove the unsupported dice group and add a new one."
                ));
            }
            check_expr(
                &draw["count"],
                Number,
                &refs,
                &format!("{place} › Number of dice"),
                &mut issues,
            );
            check_expr(
                &draw["sides"],
                Number,
                &refs,
                &format!("{place} › Sides"),
                &mut issues,
            );
            if let Some(count) = draw["count"].as_i64() {
                if !(0..=100).contains(&count) {
                    issues.push(format!("{place}: use between 0 and 100 dice."));
                } else {
                    literal_total += count;
                }
            }
            let sides = draw["sides"].as_i64();
            if sides.is_some_and(|sides| !(2..=1000).contains(&sides)) {
                issues.push(format!("{place}: use between 2 and 1,000 sides."));
            }
            if let Some(again) = draw.get("again").filter(|again| !again.is_null()) {
                check_expr(
                    again,
                    Any,
                    &refs,
                    &format!("{place} › Roll again at"),
                    &mut issues,
                );
                if draws.len() != 1 || draw["together"] == true {
                    issues.push(format!(
                        "{place}: repeating faces need one dice group rolled separately."
                    ));
                }
                if again
                    .as_i64()
                    .is_some_and(|again| again < 2 || sides.is_some_and(|sides| again > sides))
                {
                    issues.push(format!(
                        "{place}: set the repeat threshold between 2 and the number of sides."
                    ));
                }
            }
        }
        if literal_total > 100 {
            issues.push("Dice: reduce the total number of dice to 100 or fewer.".into());
        }
    } else {
        issues.push("Dice: restore the dice group list.".into());
    }

    refs.insert("$faces".into(), List);
    bind(program, "resolve", &mut refs, &mut issues);
    if let Some(report) = program["report"].as_object() {
        for &(key, label, kind) in REPORT {
            if let Some(value) = report.get(key) {
                check_expr(value, kind, &refs, label, &mut issues);
            } else {
                issues.push(format!("Result › {label}: add a result value."));
            }
        }
        if report.keys().any(|key| report_field(key).is_none()) {
            issues.push("Result: move custom values into Additional result details.".into());
        }
    } else {
        issues.push("Result: choose the values the table will see.".into());
    }
    issues
}

pub(crate) fn validate_book(book: &Book) -> Vec<String> {
    book.mechanics.get(KEY).map_or_else(Vec::new, |program| {
        validate(program, external_refs(&book.mechanics))
    })
}

fn change(s: &mut Studio, edit: impl FnOnce(&mut Value)) {
    let Some(mut program) = s.mechanic(KEY).filter(|program| program["version"] == 1) else {
        return;
    };
    edit(&mut program);
    s.set_mechanic(KEY, program);
}

fn replace(s: &mut Studio, path: &str, value: Value) {
    change(s, |program| {
        if let Some(target) = program.pointer_mut(path) {
            *target = value;
        }
    });
}

fn remove_row(s: &mut Studio, path: &str, i: usize) {
    change(s, |program| {
        if let Some(rows) = program.pointer_mut(path).and_then(Value::as_array_mut)
            && i < rows.len()
        {
            rows.remove(i);
        }
    });
}

fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

fn insert_row(s: &mut Studio, path: &str, value: Value) {
    change(s, |program| {
        if let Some(rows) = program.pointer_mut(path).and_then(Value::as_array_mut) {
            rows.push(value);
        }
    });
}

fn fresh(names: impl Iterator<Item = String>, base: &str) -> String {
    let names: BTreeSet<_> = names.collect();
    if !names.contains(base) {
        return base.to_string();
    }
    (2..)
        .map(|i| format!("{base} {i}"))
        .find(|name| !names.contains(name))
        .unwrap()
}

fn references(value: &Value, want: &str) -> bool {
    value.as_str() == Some(want)
        || value
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| references(row, want)))
        || value
            .as_object()
            .is_some_and(|rows| rows.values().any(|row| references(row, want)))
}

fn rewrite_refs(value: &mut Value, old: &str, new: &str) {
    if value.as_str() == Some(old) {
        *value = json!(new);
    } else if let Some(rows) = value.as_array_mut() {
        for row in rows {
            rewrite_refs(row, old, new);
        }
    } else if let Some(rows) = value.as_object_mut() {
        for row in rows.values_mut() {
            rewrite_refs(row, old, new);
        }
    }
}

fn rename_binding(program: &mut Value, section: &str, i: usize, next: &str) -> bool {
    if !binding_name_valid(next)
        || ["setup", "resolve"].iter().any(|key| {
            program[*key]
                .as_array()
                .into_iter()
                .flatten()
                .any(|row| row[0] == next)
        })
    {
        return false;
    }
    let Some((old, _)) = program[section].get(i).and_then(binding) else {
        return false;
    };
    let old = format!("${old}");
    let new = format!("${next}");
    for key in ["setup", "resolve"] {
        if let Some(rows) = program[key].as_array_mut() {
            for row in rows {
                if let Some(expr) = row.get_mut(1) {
                    rewrite_refs(expr, &old, &new);
                }
            }
        }
    }
    rewrite_refs(&mut program["draws"], &old, &new);
    rewrite_refs(&mut program["report"], &old, &new);
    program[section][i][0] = json!(next);
    true
}

fn binding_is_used(program: &Value, name: &str) -> bool {
    let token = format!("${name}");
    ["setup", "resolve"].iter().any(|key| {
        program[*key]
            .as_array()
            .into_iter()
            .flatten()
            .any(|row| row.get(1).is_some_and(|expr| references(expr, &token)))
    }) || references(&program["draws"], &token)
        || references(&program["report"], &token)
}

fn action(k: &Kit, key: &str, label: &str, apply: impl Fn(&mut Studio) + 'static) -> El {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(apply)
        .build(k)
        .key(key.to_string())
}

fn text_value(
    s: &Studio,
    k: &Kit,
    key: &str,
    label: &str,
    value: &str,
    apply: impl Fn(&mut Studio, &str) + 'static,
) -> El {
    let shown = value.to_string();
    let state = TextEdit::new(value);
    let draft = s.drafts.get(key).unwrap_or(&state);
    let edit_key = key.to_string();
    let commit_key = key.to_string();
    Field::new()
        .label(label)
        .control(
            TextInput::new(draft)
                .label(label)
                .width(None)
                .on_edit(move |s: &mut Studio| {
                    s.drafts
                        .entry(edit_key.clone())
                        .or_insert_with(|| TextEdit::new(&shown))
                })
                .on_change(move |s: &mut Studio, _| {
                    if let Some(value) = s.drafts.get(&commit_key).map(|draft| draft.text.clone()) {
                        apply(s, &value);
                    }
                })
                .build(k),
        )
        .build(k)
        .key(key.to_string())
}

fn section(k: &Kit, label: &str) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .child(shell::kicker(k, label))
}

#[derive(Clone, Copy)]
enum Picker {
    Normal,
    Sheet,
    Section,
}

struct Editor<'a> {
    s: &'a Studio,
    k: &'a Kit,
    prefix: String,
    sections: Vec<(String, String)>,
    sheet: Vec<(String, String)>,
}

impl Editor<'_> {
    fn key(&self, path: &str, part: &str) -> String {
        format!("{}{path}-{part}", self.prefix)
    }

    fn select(
        &mut self,
        key: &str,
        label: &str,
        options: &[(String, String)],
        current: &str,
        apply: impl Fn(&mut Studio, &str) + Clone + 'static,
    ) -> El {
        pickers::choice_chips(self.k, label, key, options, &[current.to_string()], apply)
    }

    fn expr(
        &mut self,
        path: &str,
        label: &str,
        value: &Value,
        refs: &Bindings,
        expected: Kind,
        picker: Picker,
    ) -> El {
        let current = match value {
            Value::Null => "none",
            Value::Bool(_) => "condition",
            Value::Number(_) => "number",
            Value::String(s) if s.starts_with('$') => "reference",
            Value::String(_) => "text",
            Value::Array(args) if args.first().and_then(Value::as_str) == Some("list") => "list",
            Value::Array(_) => "operation",
            Value::Object(_) => "map",
        };
        let modes = [
            ("number", "Whole number", Number),
            ("text", "Text", Text),
            ("condition", "Yes or no", Condition),
            ("list", "List", List),
            ("map", "Named values", Map),
            ("none", "No value", Missing),
            ("reference", "Use an existing value", Any),
            ("operation", "Calculate a value", Any),
        ]
        .into_iter()
        .filter(|(mode, _, kind)| *mode == current || expected.accepts(*kind))
        .map(|(key, shown, _)| (key.to_string(), shown.to_string()))
        .collect::<Vec<_>>();
        let path_owned = path.to_string();
        let mut out = col().w_full().min_w(0.0).gap(6.0).child(self.select(
            &self.key(path, "kind"),
            label,
            &modes,
            current,
            move |s, next| {
                let value = match next {
                    "number" => default_expr(Number),
                    "text" => default_expr(Text),
                    "condition" => default_expr(Condition),
                    "list" => default_expr(List),
                    "map" => default_expr(Map),
                    "none" => Value::Null,
                    "reference" => json!("$"),
                    "operation" => json!([]),
                    _ => return,
                };
                // A NumberField or TextInput for the old expression must not
                // retain its draft when the same path changes expression kind.
                clear_inputs(s);
                replace(s, &path_owned, value);
            },
        ));
        let path_owned = path.to_string();
        match current {
            "number" => {
                out = out.child(pickers::number(
                    self.k,
                    self.s,
                    &self.key(path, "number"),
                    label,
                    value.as_i64().unwrap_or_default(),
                    -(1_i64 << 53)..=(1_i64 << 53),
                    move |s, number| replace(s, &path_owned, json!(number)),
                ));
            }
            "condition" => {
                let current = value == true;
                out = out.child(pickers::switch(
                    self.k,
                    label,
                    &self.key(path, "condition"),
                    current,
                    move |s| replace(s, &path_owned, json!(!current)),
                ));
            }
            "text" => {
                let current = value.as_str().unwrap_or_default();
                if matches!(picker, Picker::Normal) {
                    out = out.child(text_value(
                        self.s,
                        self.k,
                        &self.key(path, "text"),
                        label,
                        current,
                        move |s, next| {
                            if next.starts_with('$') {
                                s.status = "Choose an existing value to insert a reference.".into();
                            } else {
                                replace(s, &path_owned, json!(next));
                            }
                        },
                    ));
                } else {
                    let options = if matches!(picker, Picker::Sheet) {
                        self.sheet.clone()
                    } else {
                        self.sections.clone()
                    };
                    out = out.child(self.select(
                        &self.key(path, "sheet"),
                        label,
                        &options,
                        current,
                        move |s, next| replace(s, &path_owned, json!(next)),
                    ));
                }
            }
            "reference" => {
                let current = value.as_str().unwrap_or_default();
                let mut refs = refs
                    .iter()
                    .filter(|(key, kind)| **key == current || expected.accepts(**kind))
                    .map(|(key, _)| (key.to_string(), reference_label(key)))
                    .collect::<Vec<_>>();
                refs.sort_by(|a, b| a.1.cmp(&b.1));
                let show_current = if refs.iter().any(|(key, _)| key == current) {
                    current
                } else {
                    ""
                };
                if refs.is_empty() {
                    out = out.child(shell::prose(
                        self.k,
                        "There are no values of this type available at this stage.",
                    ));
                } else {
                    out = out.child(self.select(
                        &self.key(path, "reference"),
                        "Value to read",
                        &refs,
                        show_current,
                        move |s, next| replace(s, &path_owned, json!(next)),
                    ));
                }
            }
            "operation" | "list" => {
                let args = value.as_array().map(Vec::as_slice).unwrap_or(&[]);
                let chosen = args.first().and_then(Value::as_str).and_then(operation);
                if current == "operation" {
                    let mut options = OPERATIONS
                        .iter()
                        .filter(|op| {
                            Some(op.key) == chosen.map(|op| op.key) || expected.accepts(op.output)
                        })
                        .map(|op| (op.key.to_string(), op.label.to_string()))
                        .collect::<Vec<_>>();
                    options.sort_by(|a, b| a.1.cmp(&b.1));
                    out = out.child(self.select(
                        &self.key(path, "operation"),
                        "Calculation",
                        &options,
                        chosen.map_or("", |op| op.key),
                        move |s, picked| {
                            if let Some(op) = operation(picked) {
                                clear_inputs(s);
                                let mut args = vec![json!(op.key)];
                                args.extend(op.args.iter().enumerate().map(|(i, (_, kind))| {
                                    if op.key == "if" && i > 0 || op.key == "or_else" && i == 1 {
                                        default_expr(expected)
                                    } else if matches!(op.key, "div" | "map_remainder") && i == 1 {
                                        json!(1)
                                    } else {
                                        default_expr(*kind)
                                    }
                                }));
                                replace(s, &path_owned, Value::Array(args));
                            }
                        },
                    ));
                }
                if let Some(op) = chosen {
                    for (i, arg) in args.iter().enumerate().skip(1) {
                        let (arg_label, mut expect) = op
                            .args
                            .get(i - 1)
                            .copied()
                            .or(op.extra)
                            .unwrap_or(("Extra input", Any));
                        if op.key == "if" && i > 1 || op.key == "or_else" && i == 2 {
                            expect = expected;
                        }
                        let arg_picker = match (op.key, i) {
                            ("field" | "other_field", 1) => Picker::Sheet,
                            ("count_fields", 1) => Picker::Section,
                            _ => Picker::Normal,
                        };
                        let arg_path = format!("{path}/{i}");
                        out = out.child(self.expr(
                            &arg_path,
                            &format!("{label} · {arg_label}"),
                            arg,
                            refs,
                            expect,
                            arg_picker,
                        ));
                        if i > op.args.len() {
                            let parent = path.to_string();
                            out = out.child(action(
                                self.k,
                                &self.key(&arg_path, "remove"),
                                &format!("Remove {arg_label} {i}"),
                                move |s| {
                                    clear_inputs(s);
                                    remove_row(s, &parent, i);
                                },
                            ));
                        }
                    }
                    if let Some((arg_label, kind)) = op.extra {
                        let path = path.to_string();
                        out = out.child(action(
                            self.k,
                            &self.key(&path, "add"),
                            &format!("Add {arg_label}"),
                            move |s| {
                                insert_row(s, &path, default_expr(kind));
                            },
                        ));
                    }
                }
            }
            "map" => {
                if let Some(map) = value.as_object() {
                    for (key, value) in map {
                        let field_path = format!("{path}/{}", escape(key));
                        let named = key.clone();
                        let parent = path.to_string();
                        out = out.child(text_value(
                            self.s,
                            self.k,
                            &self.key(&field_path, "name"),
                            "Detail name",
                            key,
                            move |s, next| {
                                let next = next.trim();
                                change(s, |program| {
                                    if let Some(row) =
                                        program.pointer_mut(&parent).and_then(Value::as_object_mut)
                                        && !next.is_empty()
                                        && !row.contains_key(next)
                                        && let Some(value) = row.remove(&named)
                                    {
                                        row.insert(next.to_string(), value);
                                    }
                                });
                            },
                        ));
                        out = out.child(self.expr(
                            &field_path,
                            &friendly(key),
                            value,
                            refs,
                            Any,
                            Picker::Normal,
                        ));
                        let parent = path.to_string();
                        let key = key.to_string();
                        out = out.child(action(
                            self.k,
                            &self.key(&field_path, "remove"),
                            &format!("Remove {}", friendly(&key)),
                            move |s| {
                                clear_inputs(s);
                                change(s, |program| {
                                    if let Some(map) =
                                        program.pointer_mut(&parent).and_then(Value::as_object_mut)
                                    {
                                        map.remove(&key);
                                    }
                                });
                            },
                        ));
                    }
                    let name = fresh(map.keys().cloned(), "Detail");
                    out = out.child(action(
                        self.k,
                        &self.key(path, "add"),
                        "Add named value",
                        move |s| {
                            change(s, |program| {
                                if let Some(map) = program
                                    .pointer_mut(&path_owned)
                                    .and_then(Value::as_object_mut)
                                {
                                    map.entry(name.clone()).or_insert(Value::Null);
                                }
                            })
                        },
                    ));
                }
            }
            _ => {}
        }
        out
    }

    fn bindings(
        &mut self,
        program: &Value,
        phase: &'static str,
        title: &str,
        refs: &mut Bindings,
    ) -> El {
        let phase_path = format!("/{phase}");
        let mut out = section(self.k, title).key(self.key(&phase_path, "section"));
        let Some(rows) = program[phase].as_array() else {
            return out.child(action(
                self.k,
                &self.key(&phase_path, "restore"),
                "Restore calculation list",
                move |s| {
                    change(s, |program| program[phase] = json!([]));
                },
            ));
        };
        for (i, entry) in rows.iter().enumerate() {
            let path = format!("{phase_path}/{i}");
            let Some((name, value)) = binding(entry) else {
                out = out.child(shell::prose(self.k, "This calculation cannot be read."));
                let parent = phase_path.clone();
                out = out.child(action(
                    self.k,
                    &self.key(&path, "remove"),
                    "Remove unreadable calculation",
                    move |s| {
                        clear_inputs(s);
                        remove_row(s, &parent, i);
                    },
                ));
                continue;
            };
            out = out.child(text_value(
                self.s,
                self.k,
                &self.key(&path, "name"),
                "Calculation name",
                name,
                move |s, next| {
                    if let Some(mut program) = s.mechanic(KEY) {
                        if rename_binding(&mut program, phase, i, next.trim()) {
                            s.set_mechanic(KEY, program);
                        } else if next.trim() != program[phase][i][0].as_str().unwrap_or_default() {
                            s.status = "Give this calculation a distinct name.".into();
                        }
                    }
                },
            ));
            out = out.child(self.expr(
                &format!("{path}/1"),
                &friendly(name),
                value,
                refs,
                Any,
                Picker::Normal,
            ));
            if binding_is_used(program, name) {
                out = out.child(shell::prose(self.k, "Used by another calculation or result. Change that reference before removing it."));
            } else {
                let parent = phase_path.clone();
                out = out.child(action(
                    self.k,
                    &self.key(&path, "remove"),
                    &format!("Remove {}", friendly(name)),
                    move |s| {
                        clear_inputs(s);
                        remove_row(s, &parent, i);
                    },
                ));
            }
            let kind = check_expr(value, Any, refs, "", &mut Vec::new());
            refs.insert(format!("${name}"), kind);
        }
        let name = fresh(
            ["setup", "resolve"]
                .iter()
                .flat_map(|key| program[*key].as_array().into_iter().flatten())
                .filter_map(|row| binding(row).map(|(name, _)| name.to_string())),
            "Calculation",
        );
        out.child(action(
            self.k,
            &self.key(&phase_path, "add"),
            "Add calculation",
            move |s| {
                insert_row(s, &phase_path, json!([name, 0]));
            },
        ))
    }

    fn draws(&mut self, program: &Value, refs: &Bindings) -> El {
        let mut out = section(self.k, "Dice");
        let Some(draws) = program["draws"].as_array() else {
            return out.child(action(
                self.k,
                &self.key("/draws", "restore"),
                "Restore dice groups",
                |s| {
                    change(s, |program| program["draws"] = json!([]));
                },
            ));
        };
        if draws.is_empty() {
            out = out.child(shell::prose(
                self.k,
                "No dice. A check can compare values without drawing.",
            ));
        }
        for (i, group) in draws.iter().enumerate() {
            let root = format!("/draws/{i}");
            let mut draw = section(self.k, &format!("Dice group {}", i + 1));
            if group.is_object() {
                for (id, label, default) in [
                    ("count", "Number of dice", 1),
                    ("sides", "Sides per die", 6),
                ] {
                    let path = format!("{root}/{id}");
                    draw = draw.child(if let Some(value) = group.get(id) {
                        self.expr(&path, label, value, refs, Number, Picker::Normal)
                    } else {
                        action(
                            self.k,
                            &self.key(&path, "restore"),
                            &format!("Set {label}"),
                            move |s| {
                                change(s, |program| program["draws"][i][id] = json!(default));
                            },
                        )
                    });
                }
                for (id, label) in [
                    ("together", "Roll this group together"),
                    ("zero_face", "Allow zero as a face"),
                ] {
                    let on = group[id] == true;
                    draw = draw.child(pickers::switch(
                        self.k,
                        label,
                        &self.key(&root, id),
                        on,
                        move |s| {
                            change(s, |program| program["draws"][i][id] = json!(!on));
                        },
                    ));
                }
                let again = group.get("again").filter(|again| !again.is_null());
                draw = draw.child(pickers::switch(
                    self.k,
                    "Roll again on high faces",
                    &self.key(&root, "repeat"),
                    again.is_some(),
                    move |s| {
                        change(s, |program| {
                            if let Some(group) = program["draws"][i].as_object_mut() {
                                if group.remove("again").is_none_or(|value| value.is_null()) {
                                    group.insert("again".into(), json!(6));
                                }
                            }
                        });
                    },
                ));
                if let Some(value) = again {
                    draw = draw.child(self.expr(
                        &format!("{root}/again"),
                        "Roll again at or above",
                        value,
                        refs,
                        Any,
                        Picker::Normal,
                    ));
                }
            }
            out = out.child(draw.child(action(
                self.k,
                &self.key(&root, "remove"),
                &format!("Remove dice group {}", i + 1),
                move |s| {
                    clear_inputs(s);
                    remove_row(s, "/draws", i);
                },
            )));
        }
        out.child(action(
            self.k,
            &self.key("/draws", "add"),
            "Add dice group",
            |s| {
                insert_row(s, "/draws", json!({"count":1,"sides":6}));
            },
        ))
    }

    fn result(&mut self, program: &Value, refs: &Bindings) -> El {
        let mut out = section(self.k, "Result");
        let Some(report) = program["report"].as_object() else {
            return out.child(action(
                self.k,
                &self.key("/report", "restore"),
                "Restore result fields",
                |s| {
                    change(s, |program| program["report"] = starter()["report"].clone());
                },
            ));
        };
        for &(id, label, kind) in REPORT {
            if let Some(value) = report.get(id) {
                out = out.child(self.expr(
                    &format!("/report/{id}"),
                    label,
                    value,
                    refs,
                    kind,
                    Picker::Normal,
                ));
            } else {
                out = out.child(action(
                    self.k,
                    &self.key(&format!("/report/{id}"), "restore"),
                    &format!("Set {label}"),
                    move |s| {
                        change(s, |program| program["report"][id] = default_expr(kind));
                    },
                ));
            }
        }
        out
    }
}

fn clear_inputs(s: &mut Studio) {
    let Some(id) = s.book.as_ref() else { return };
    let prefix = format!("pinned-check-{id}/");
    s.drafts.retain(|key, _| !key.starts_with(&prefix));
    s.rules_numbers.retain(|key, _| !key.starts_with(&prefix));
}

fn sheet_choices(book: &Book) -> (Vec<(String, String)>, Vec<(String, String)>) {
    let mut sheet = Vec::new();
    let mut sections = Vec::new();
    if let Some(fields) = book.character.get("fields").and_then(Value::as_array) {
        for field in fields {
            let id = field.get("id").and_then(Value::as_str).unwrap_or("");
            if id.is_empty() {
                continue;
            }
            let label = field.get("label").and_then(Value::as_str).unwrap_or(id);
            sheet.push((id.to_string(), label.to_string()));
        }
    }
    if let Some(rows) = book
        .character_library
        .get("schema")
        .and_then(Value::as_array)
    {
        for section in rows {
            let id = section.get("id").and_then(Value::as_str).unwrap_or("");
            if id.is_empty() {
                continue;
            }
            let label = section.get("title").and_then(Value::as_str).unwrap_or(id);
            sections.push((id.to_string(), label.to_string()));
        }
    }
    (sheet, sections)
}

fn editor<'a>(s: &'a Studio, k: &'a Kit, book: &Book) -> Editor<'a> {
    let (sheet, sections) = sheet_choices(book);
    Editor {
        s,
        k,
        prefix: format!("pinned-check-{}/", book.id),
        sections,
        sheet,
    }
}

fn sources(s: &Studio, k: &Kit, program: &Value) -> El {
    let mut out = section(k, "Rating sections");
    let current: Vec<String> = program["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    if current.is_empty() {
        out = out.child(shell::prose(
            k,
            "No rating sections yet. Add the sheet sections this check may read.",
        ));
    }
    out = out.child(pickers::removable_chips(
        k,
        "pinned-check-sources",
        &current,
        |s, index| {
            change(s, |program| {
                if let Some(rows) = program["sources"].as_array_mut()
                    && index < rows.len()
                {
                    rows.remove(index);
                }
            });
        },
    ));
    if s.book_editable() {
        out = out.child(pickers::add_row(
            k,
            s,
            "pinned-check-source",
            "Section name",
            |s, name| {
                let name = name.trim();
                if name.is_empty() {
                    return;
                }
                change(s, |program| {
                    if !program["sources"].is_array() {
                        program["sources"] = json!([]);
                    }
                    if let Some(rows) = program["sources"].as_array_mut()
                        && !rows.iter().any(|row| row.as_str() == Some(name))
                    {
                        rows.push(json!(name));
                    }
                });
            },
        ));
    }
    out
}

pub(crate) fn page(s: &Studio, k: &Kit) -> El {
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .child(crate::procedure_ui::author::value_tabs(s, k))
        .child(paper::lead(
            k,
            "Author the check this Book pins when a table opens. The engine reads this program. Narration does not.",
        ));
    let Some(book) = s.open_book_doc() else {
        return paper::page(
            k,
            "engine-check-scroll",
            "Engine values / Check",
            "Pinned check",
            body,
        );
    };
    let Some(program) = book.mechanics.get(KEY).cloned() else {
        body = body.child(shell::prose(
            k,
            "No pinned check yet. Start one to choose the dice, the calculations, and the result the table sees.",
        ));
        if s.book_editable() {
            body = body.child(action(
                k,
                "pinned-check-start",
                "Start a pinned check",
                |s| {
                    s.set_mechanic(KEY, starter());
                },
            ));
        }
        return paper::page(
            k,
            "engine-check-scroll",
            "Engine values / Check",
            "Pinned check",
            body,
        );
    };
    for issue in validate_book(book) {
        body = body.child(shell::prose(k, &issue));
    }
    if !s.book_editable() {
        body = body.child(shell::prose(k, "Make a copy to edit this check."));
        return paper::page(
            k,
            "engine-check-scroll",
            "Engine values / Check",
            "Pinned check",
            body,
        );
    }
    let mut editor = editor(s, k, book);
    let mut refs = external_refs(&book.mechanics);
    body = body
        .child(sources(s, k, &program))
        .child(editor.bindings(&program, "setup", "Before the roll", &mut refs))
        .child(editor.draws(&program, &refs));
    refs.insert("$faces".into(), List);
    body = body
        .child(editor.bindings(&program, "resolve", "After the roll", &mut refs))
        .child(editor.result(&program, &refs))
        .child(action(
            k,
            "pinned-check-remove",
            "Remove pinned check",
            |s| {
                if !s.book_editable() {
                    return;
                }
                if let Some(book) = s
                    .books
                    .iter_mut()
                    .find(|book| Some(&book.id) == s.book.as_ref())
                {
                    book.mechanics.remove(KEY);
                    s.dirty = true;
                }
            },
        ));
    paper::page(
        k,
        "engine-check-scroll",
        "Engine values / Check",
        "Pinned check",
        body,
    )
}

pub(crate) fn inspector(s: &Studio, k: &Kit) -> El {
    let mut panel = col()
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .child(shell::kicker(k, "Pinned check"))
        .child(paper::side_title(k, "Check"));
    let Some(book) = s.open_book_doc() else {
        return shell::scrolling(
            panel.child(shell::prose(k, "Open a Book to author its pinned check.")),
        );
    };
    if book.mechanics.get(KEY).is_none() {
        panel = panel.child(shell::prose(
            k,
            "This Book has no pinned check. Start one on the Pinned check page.",
        ));
    } else {
        let issues = validate_book(book);
        if issues.is_empty() {
            panel = panel.child(shell::prose(k, "The pinned check is ready to save."));
        } else {
            for issue in issues {
                panel = panel.child(shell::prose(k, &issue));
            }
        }
    }
    shell::scrolling(panel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_program_changes_the_outcome_when_the_target_changes() {
        let mut program = starter();
        let request = |program: &Value, face: i64| json!({"program": program, "rules": {}, "sheet": {}, "name": "Mara", "inputs": {}, "faces": [face]});
        let hit = enedi_core::checks::evaluate(&request(&program, 6).to_string()).unwrap();
        assert!(
            hit.contains("\"success\":true") || hit.contains("\"success\": true"),
            "{hit}"
        );
        program["setup"][0][1] = json!(20);
        let miss = enedi_core::checks::evaluate(&request(&program, 6).to_string()).unwrap();
        assert!(
            miss.contains("\"success\":false") || miss.contains("\"success\": false"),
            "{miss}"
        );
        assert!(validate(&starter(), Bindings::new()).is_empty());
        let mut broken = starter();
        broken["report"]["success"] = json!("$missing");
        assert!(!validate(&broken, Bindings::new()).is_empty());
    }
}
