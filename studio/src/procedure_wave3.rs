//! Structured controls for the version-one procedure expressions used by Wave 3.
//! The inspector edits the same document the Rust offers and executor read.

use super::author;
use super::*;
use crate::{paper, pickers};
use std::collections::{BTreeMap, BTreeSet};

#[path = "procedure_fields.rs"]
mod fields;
#[cfg(test)]
pub(crate) use fields::{fresh_step, keys as step_fields};
#[path = "procedure_answers.rs"]
mod answers;
#[path = "procedure_board_steps.rs"]
mod board_steps;
#[path = "procedure_card_steps.rs"]
mod card_steps;
#[path = "procedure_compose.rs"]
mod compose;
#[path = "procedure_joint.rs"]
pub(crate) mod joint;
#[path = "procedure_memory.rs"]
mod memory;
#[path = "procedure_pay.rs"]
mod pay;
#[path = "procedure_turns.rs"]
mod turns;

const MATH: &[(&str, &str)] = &[
    ("add", "Add"),
    ("sub", "Subtract"),
    ("mul", "Multiply"),
    ("div", "Divide"),
    ("half", "Half"),
    ("cap", "Cap at"),
    ("min", "Lowest"),
    ("max", "Highest"),
];
const RELATIONS: &[(&str, &str)] = &[
    ("eq", "Equal to"),
    ("gt", "Greater than"),
    ("gte", "At least"),
    ("lt", "Less than"),
    ("lte", "At most"),
];
const ROUNDING: &[(&str, &str)] = &[
    ("floor", "Down"),
    ("ceil", "Up"),
    ("zero", "Toward zero"),
    ("nearest", "Nearest whole number"),
    ("even", "Nearest, halves to even"),
];
const ROLL_RESULTS: &[(&str, &str)] = &[
    ("sum", "Sum of faces"),
    ("highest", "Highest face"),
    ("lowest", "Lowest face"),
    ("difference", "Highest minus lowest"),
    ("count", "Number of faces"),
    ("successes", "Scored total"),
    ("margin", "Margin"),
    ("faces", "Each face"),
    ("hit", "Hit faces"),
    ("width", "Matching set size"),
    ("height", "Matching set face"),
    ("symbols", "Dice showing a symbol"),
];
const COMPARE_RESULTS: &[(&str, &str)] = &[
    ("margin", "Margin"),
    ("left", "Left value"),
    ("right", "Right value"),
];
#[derive(Clone)]
struct Site {
    procedure: String,
    prefix: String,
    path: String,
}

/// The name of a site that sits beside the actions, not inside one.
const BOOK: &str = "@book";

impl Site {
    fn new(s: &Studio, proc: &Value, path: String) -> Self {
        Self {
            procedure: pid(proc),
            prefix: format!("w3-{}-{}", s.book.as_deref().unwrap_or(""), pid(proc)),
            path,
        }
    }

    fn child(&self, field: impl std::fmt::Display) -> Self {
        let mut next = self.clone();
        next.path.push('/');
        next.path.push_str(&field.to_string());
        next
    }

    fn key(&self, action: &str) -> String {
        format!("{}{}/{}", self.prefix, self.path, action)
    }

    fn edit(&self, s: &mut Studio, edit: impl FnOnce(&mut Value)) {
        let whole = self.procedure == BOOK;
        if !s.book_editable() || (!whole && open_id(s) != self.procedure) {
            return;
        }
        let mut doc = document_map(s);
        if whole {
            let mut all = Value::Object(doc);
            let Some(node) = all.pointer_mut(&self.path) else {
                return;
            };
            snapshot(s);
            edit(node);
            if let Value::Object(doc) = all {
                save_document(s, doc);
            }
            return;
        }
        let Some(node) = doc
            .get_mut("procedures")
            .and_then(Value::as_array_mut)
            .and_then(|rows| rows.iter_mut().find(|row| row["id"] == self.procedure))
            .and_then(|proc| proc.pointer_mut(&self.path))
        else {
            return;
        };
        snapshot(s);
        edit(node);
        save_document(s, doc);
    }

    fn field(&self, s: &mut Studio, field: &str, value: Value) {
        self.edit(s, |node| {
            if let Some(fields) = node.as_object_mut() {
                fields.insert(field.into(), value);
            }
        });
    }
}

#[derive(Clone)]
struct Binding {
    label: String,
    kind: &'static str,
    capture: Option<&'static str>,
}

type Bindings = BTreeMap<String, Binding>;

fn name_of(step: &Value) -> Option<&str> {
    match step["op"].as_str()? {
        "set" => step["name"].as_str().or_else(|| step["as"].as_str()),
        "roll" => Some(step["as"].as_str().unwrap_or("roll")),
        "compare" => Some(step["as"].as_str().unwrap_or("compare")),
        _ => step["as"].as_str(),
    }
}

fn bind(step: &Value, known: &mut Bindings) {
    if let Some(name) = step["name_as"].as_str().filter(|name| !name.is_empty()) {
        let label = pretty(name);
        known.insert(
            name.into(),
            Binding {
                label,
                kind: "entity",
                capture: None,
            },
        );
    }
    if step["op"] == "branch" {
        let mut left = known.clone();
        let mut right = known.clone();
        if let Some(steps) = step["then"].as_array() {
            for step in steps {
                bind(step, &mut left);
            }
        }
        if let Some(steps) = step["else"].as_array() {
            for step in steps {
                bind(step, &mut right);
            }
        }
        // A newly stored result is available after a branch only if both paths store it.
        known.extend(left.into_iter().filter(|(id, item)| {
            right
                .get(id)
                .is_some_and(|other| other.kind == item.kind && other.capture == item.capture)
        }));
        return;
    }
    if step["op"] == "board" {
        return board_steps::bind(step, known);
    }
    if matches!(
        through(step, "op"),
        "gather" | "select" | "contest" | "grade"
    ) {
        return compose::bind(step, known);
    }
    if step["op"] == "spin" {
        return memory::bind(step, known);
    }
    if step["op"] == "pay" {
        return pay::bind(step, known);
    }
    if step["op"] == "respond" {
        return answers::bind(step, known);
    }
    let (kind, capture) = match step["op"].as_str() {
        Some("roll") => ("number", Some("roll")),
        Some("compare") => ("number", Some("compare")),
        Some("read") => ("number", None),
        // Several answers are no one value. Later steps count them instead.
        Some("choice")
            if step["ask"].is_object() && (turns::together(step) || !step["sealed"].is_null()) =>
        {
            return joint::bind_answers(step, known);
        }
        Some("trick" | "climb") => ("answers", None),
        Some("set" | "choice") => match step["type"].as_str() {
            Some("boolean") => ("boolean", None),
            Some("text") => ("text", None),
            Some("card") => ("card", None),
            Some("face") => ("face", None),
            Some("number") | None if !step["value"]["lit"].is_boolean() => ("number", None),
            None => ("boolean", None),
            _ => return,
        },
        Some("place") if step["new"] == true => ("card", None),
        _ => return,
    };
    if let Some(id) = name_of(step).filter(|id| !id.is_empty()) {
        known.insert(
            id.into(),
            Binding {
                label: step["label"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| pretty(id)),
                kind,
                capture,
            },
        );
    }
}

fn all_steps(steps: &[Value], visit: &mut impl FnMut(&Value)) {
    for step in steps {
        visit(step);
        for field in ["then", "else", "steps"] {
            if let Some(children) = step[field].as_array() {
                all_steps(children, visit);
            }
        }
    }
}

struct Editor<'a> {
    s: &'a Studio,
    k: &'a Kit,
    proc: &'a Value,
    doc: serde_json::Map<String, Value>,
    offer: bool,
}

fn column() -> El {
    col().w_full().min_w(0.0).gap(6.0)
}

/// A choice group stays compact until the author opens it. The selected
/// caption is visible even when the choices are folded.
fn chooser(
    s: &Studio,
    k: &Kit,
    key: &str,
    label: &str,
    options: &[(String, String)],
    current: &str,
    choose: impl Fn(&mut Studio, &str) + Clone + 'static,
) -> El {
    let open = s.drafts.get(key).is_some_and(|draft| draft.text == "open");
    let caption = options
        .iter()
        .find(|(id, _)| id == current)
        .map(|(_, label)| label.as_str());
    let menu = key.to_owned();
    let mut panel = column().child(press(
        k,
        &format!("{label}: {}", caption.unwrap_or("Choose…")),
        key.to_string(),
        open,
        move |s| remember(s, &menu, if open { "" } else { "open" }),
    ));
    if caption.is_none() && !current.is_empty() {
        panel = panel.child(shell::prose(
            k,
            "The saved selection is unavailable here. Choose a replacement.",
        ));
    }
    if open {
        if options.is_empty() {
            panel = panel.child(shell::prose(k, "No compatible choices here yet."));
        }
        for (id, name) in options {
            let menu = key.to_owned();
            let pick = id.clone();
            let choose = choose.clone();
            panel = panel.child(press(
                k,
                name,
                format!("{key}/{id}"),
                current == id,
                move |s| {
                    choose(s, &pick);
                    remember(s, &menu, "");
                },
            ));
        }
    }
    panel
}

fn choices(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(id, label)| ((*id).into(), (*label).into()))
        .collect()
}

fn literal(kind: &str, n: i64) -> Value {
    if kind == "boolean" {
        json!({"lit":true, "type":"boolean"})
    } else {
        json!({"lit":n})
    }
}

fn through<'a>(node: &'a Value, field: &str) -> &'a str {
    node.get(field).and_then(Value::as_str).unwrap_or("")
}

fn expr_form(node: &Value) -> &str {
    if node.get("lit").is_some() || !node.is_object() {
        if node["lit"].is_boolean() || node.is_boolean() {
            "boolean"
        } else {
            "number"
        }
    } else if node.get("read").is_some() {
        "read"
    } else if node.get("ref").is_some() {
        if node.get("reading").is_some() {
            ""
        } else {
            "ref"
        }
    } else if let Some(op) = node["calc"].as_str() {
        op
    } else {
        [
            "all", "any", "not", "fact", "after", "asked", "item", "event", "pot", "picked",
            "graded", "pieces", "done",
        ]
        .into_iter()
        .find(|key| node.get(*key).is_some())
        .unwrap_or("")
    }
}

impl<'a> Editor<'a> {
    fn new(s: &'a Studio, k: &'a Kit, proc: &'a Value, offer: bool) -> Self {
        Self {
            s,
            k,
            proc,
            doc: document_map(s),
            offer,
        }
    }

    fn definitions(&self, group: &str) -> impl Iterator<Item = &Value> {
        self.doc
            .get(group)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    }

    fn references(&self, known: &Bindings, kind: &str) -> Vec<(String, String)> {
        let mut refs = vec![];
        for (group, prefix, source) in [
            ("resources", "resource", "Resource"),
            ("tracks", "track", "Track"),
            ("values", "value", "Engine value"),
            ("derived", "derived", "Changing value"),
            ("conditions", "condition", "While they are"),
        ] {
            for item in self.definitions(group) {
                let id = pid(item);
                let sort = match item["type"].as_str() {
                    _ if group == "conditions" => "boolean",
                    Some("switch") => "boolean",
                    sort => sort.unwrap_or("number"),
                };
                if !id.is_empty() && sort == kind {
                    refs.push((
                        format!("{prefix}.{id}"),
                        format!("{source} · {}", label_of(item)),
                    ));
                }
            }
        }
        // Reading this is what makes an action aim at someone.
        if !self.offer && self.proc.is_object() {
            for item in self.definitions("derived") {
                if item["type"].as_str().unwrap_or("number") == kind {
                    refs.push((
                        format!("aim.derived.{}", pid(item)),
                        format!("The one aimed at · {}", label_of(item)),
                    ));
                }
            }
        }
        if kind == "number"
            && self
                .doc
                .get("journeys")
                .is_some_and(|row| row["fight"].is_object())
        {
            refs.push(("fight.foes".into(), "Foes still standing here".into()));
        }
        if let Some(table) = self.doc.get("table").filter(|_| kind == "number") {
            refs.extend(enedi_core::teams::names(&json!({"table": table})));
        }
        if let Some(turns) = self.doc.get("turns").filter(|_| kind == "number") {
            refs.extend(enedi_core::turns::refs(&json!({"turns": turns})));
        }
        for input in self.proc["inputs"].as_array().into_iter().flatten() {
            if let Some(name) = input["name"].as_str().filter(|_| input["type"] == kind) {
                refs.push((
                    format!("input.{name}"),
                    format!("Input · {}", label_of(input)),
                ));
            }
        }
        for (id, entry) in known {
            if entry.kind == kind {
                refs.push((id.clone(), format!("Earlier result · {}", entry.label)));
            }
        }
        refs
    }

    fn reading(
        &self,
        site: &Site,
        node: &Value,
        known: &Bindings,
        source_field: &'static str,
        step: bool,
    ) -> El {
        let source = through(node, source_field);
        let captures: Vec<_> = known
            .iter()
            .filter(|(_, row)| row.capture.is_some())
            .map(|(id, row)| (id.clone(), format!("Earlier result · {}", row.label)))
            .collect();
        let source_site = site.clone();
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("source"),
            "Result",
            &captures,
            source,
            move |s, id| {
                source_site.edit(s, |value| {
                    value[source_field] = json!(id);
                    // A different producer can have a different set of readings.
                    value["reading"] = json!("sum");
                    value.as_object_mut().map(|row| row.remove("at"));
                })
            },
        ));
        let results = match known.get(source).and_then(|row| row.capture) {
            Some("compare") => COMPARE_RESULTS,
            _ => ROLL_RESULTS,
        };
        let current = node["reading"].as_str().unwrap_or("sum");
        let current = if results == COMPARE_RESULTS && current == "sum" {
            "margin"
        } else {
            current
        };
        let reading_site = site.clone();
        let symbols = self.symbols();
        let first_symbol = symbols[0].0.clone();
        panel = panel.child(chooser(
            self.s,
            self.k,
            &site.key("reading"),
            "Read",
            &choices(results),
            current,
            move |s, id| {
                reading_site.edit(s, |node| {
                    node["reading"] = json!(id);
                    if id == "symbols" {
                        node["at"] = json!({"lit": first_symbol});
                    } else if matches!(id, "width" | "height") {
                        if node["at"]["lit"].is_string() {
                            node["at"] = Value::Null;
                        }
                        if node["at"].is_null() {
                            node["at"] = literal("number", 0);
                        }
                    } else {
                        node.as_object_mut().unwrap().remove("at");
                    }
                })
            },
        ));
        if current == "symbols" {
            let place = site.clone();
            panel = panel.child(chooser(
                self.s,
                self.k,
                &site.key("symbol"),
                "Symbol",
                &symbols,
                node["at"]["lit"].as_str().unwrap_or(""),
                move |s, id| place.field(s, "at", json!({"lit": id})),
            ));
        } else if matches!(current, "width" | "height")
            || (current == "count" && node.get("at").is_some())
        {
            panel = panel.child(self.expression(
                site,
                "at",
                "Minimum face",
                &node["at"],
                known,
                "number",
                0,
            ));
        } else if current == "count" {
            let place = site.clone();
            panel = panel.child(press(
                self.k,
                "Count only faces meeting a minimum",
                site.key("add-minimum"),
                false,
                move |s| place.field(s, "at", literal("number", 1)),
            ));
        }
        if step && captures.is_empty() {
            panel = panel.child(shell::prose(
                self.k,
                "Add a roll or comparison earlier in this path.",
            ));
        }
        panel
    }

    /// Every symbol the book's own dice can show, then the blank face.
    fn symbols(&self) -> Vec<(String, String)> {
        let mut found: Vec<(String, String)> = Vec::new();
        for face in self
            .definitions("instruments")
            .filter_map(|die| die["faces"].as_array())
            .flatten()
        {
            if let Some(name) = face["value"]["symbol"].as_str() {
                if !found.iter().any(|(id, _)| id == name) {
                    found.push((name.to_owned(), pretty(name)));
                }
            }
        }
        found.push(("blank".into(), "Blank".into()));
        found
    }

    #[allow(clippy::too_many_arguments)]
    fn expression(
        &self,
        parent: &Site,
        field: &'static str,
        title: &str,
        node: &Value,
        known: &Bindings,
        kind: &'static str,
        default: i64,
    ) -> El {
        self.expr(
            &parent.child(field),
            node,
            title,
            known,
            kind,
            default,
            Some((parent, field)),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn expr(
        &self,
        site: &Site,
        node: &Value,
        title: &str,
        known: &Bindings,
        kind: &'static str,
        default: i64,
        root: Option<(&Site, &'static str)>,
    ) -> El {
        let form = expr_form(node);
        let refs = self.references(known, kind);
        let first_count = self.first_count(known);
        let first_pieces = self.first_pieces();
        let first_held = self.first_held(known, kind);
        let first_sum = self.first_sum(known);
        let first_grade = self.first_grade(known);
        let first_pot = self.first_pot(kind);
        let first_event = self.first_event(known, kind);
        let first_done = memory::first_done(&self.doc);
        let mut forms = choices(&[(
            kind,
            if kind == "boolean" {
                "Yes or no"
            } else {
                "Number"
            },
        )]);
        if !refs.is_empty() || form == "ref" {
            forms.extend(choices(&[("ref", "Named value")]));
        }
        if kind == "boolean" {
            forms.extend(choices(RELATIONS));
            forms.extend(choices(&[
                ("all", "All conditions"),
                ("any", "Any condition"),
                ("not", "Not"),
            ]));
            if !self.doc.get("facts").is_none_or(Value::is_null) || form == "fact" {
                forms.extend(choices(&[("fact", "Known fact")]));
            }
            if first_held.is_some() || form == "item" {
                forms.extend(choices(&[("item", "What is true of each one")]));
            }
            if first_grade.is_some() || form == "graded" {
                forms.extend(choices(&[("graded", "Which result came up")]));
            }
            if self.offer {
                forms.extend(choices(&[("after", "After another procedure")]));
            }
        } else {
            if known.values().any(|entry| entry.capture.is_some()) || form == "read" {
                forms.extend(choices(&[("read", "Read a result")]));
            }
            if first_count.is_some() || form == "asked" {
                forms.extend(choices(&[("asked", "How many players answered")]));
            }
            if first_pieces.is_some() || form == "pieces" {
                forms.extend(choices(&[("pieces", "How many pieces on a board")]));
            }
            if compose::in_scope(known) || form == "item" {
                forms.extend(choices(&[("item", "What each one has")]));
            }
            if first_sum.is_some() || form == "picked" {
                forms.extend(choices(&[("picked", "Over what was picked")]));
            }
            if first_done.is_some() || form == "done" {
                forms.extend(choices(&[("done", "How often something was done")]));
            }
            forms.extend(choices(if self.offer { &MATH[..2] } else { MATH }));
        }
        if first_pot.is_some() || form == "pot" {
            forms.extend(choices(&[("pot", "What a pot holds")]));
        }
        if first_event.is_some() || form == "event" {
            forms.extend(choices(&[("event", "About what can be answered")]));
        }
        let first_ref = refs.first().map(|(id, _)| id.clone());
        let first_capture = known
            .iter()
            .find(|(_, entry)| entry.capture.is_some())
            .map(|(id, _)| id.clone());
        let facts: Vec<_> = self
            .definitions("facts")
            .filter_map(|row| {
                let id = row.as_str().unwrap_or_else(|| through(row, "id"));
                (!id.is_empty()).then(|| {
                    (
                        id.to_owned(),
                        if row.is_string() {
                            pretty(id)
                        } else {
                            label_of(row)
                        },
                    )
                })
            })
            .collect();
        let procedures: Vec<_> = self
            .definitions("procedures")
            .filter(|row| pid(row) != site.procedure)
            .map(|row| (pid(row), label_of(row)))
            .collect();
        let first_fact = facts.first().map(|(id, _)| id.clone());
        let first_proc = procedures.first().map(|(id, _)| id.clone());
        let place = site.clone();
        let root_owned = root.map(|(parent, field)| (parent.clone(), field));
        let old_form = form.to_owned();
        let mut panel = column().child(chooser(self.s, self.k, &site.key("form"), title, &forms, form,
            move |s, next| {
                if next == old_form { return; }
                let change = |old: &Value| match next {
                    "ref" => json!({"ref": first_ref.as_deref().unwrap_or("")}),
                    "read" => json!({"read": first_capture.as_deref().unwrap_or(""), "reading":"sum"}),
                    "asked" => first_count.clone().unwrap_or_else(|| literal(kind, default)),
                    "pieces" => first_pieces.clone().unwrap_or_else(|| literal(kind, default)),
                    "item" => first_held.clone().unwrap_or_else(|| literal(kind, default)),
                    "picked" => first_sum.clone().unwrap_or_else(|| literal(kind, default)),
                    "graded" => first_grade.clone().unwrap_or_else(|| literal(kind, default)),
                    "pot" => first_pot.clone().unwrap_or_else(|| literal(kind, default)),
                    "done" => first_done.clone().unwrap_or_else(|| literal(kind, default)),
                    "event" => first_event.clone().unwrap_or_else(|| literal(kind, default)),
                    "fact" => json!({"fact": first_fact.as_deref().unwrap_or("")}),
                    "after" => json!({"after": first_proc.as_deref().unwrap_or("")}),
                    "all" | "any" => json!({(next): [old.as_object().map(|_| old.clone()).unwrap_or_else(|| literal("boolean",0)), literal("boolean",0)]}),
                    "not" => json!({"not": old.as_object().map(|_| old.clone()).unwrap_or_else(|| literal("boolean",0))}),
                    "number" | "boolean" => literal(kind, default),
                    op => {
                        let old_calc = old["calc"].as_str().unwrap_or("");
                        let same = RELATIONS.iter().any(|(id, _)| *id == old_calc) == (kind == "boolean");
                        let left = if kind == "number" && !old.is_null() && old_calc.is_empty() {
                            if old.is_object() { old.clone() } else { literal("number", old.as_i64().unwrap_or(default)) }
                        } else { literal("number", default) };
                        let mut result = if op == "half" {
                            json!({"calc":"half", "of":[left], "round":"floor"})
                        } else {
                            json!({"calc":op, "of":[left, literal("number", if op == "div" {1} else {0})]})
                        };
                        if !old_calc.is_empty() && same && old["of"].is_array() {
                            result["of"] = old["of"].clone();
                        }
                        if op == "half" {
                            let first = result["of"]
                                .as_array()
                                .and_then(|rows| rows.first())
                                .cloned()
                                .unwrap_or(left);
                            result["of"] = json!([first]);
                            result["round"] = json!(old["round"].as_str().unwrap_or("floor"));
                        } else if result["of"].as_array().is_none_or(|rows| rows.len() < 2) {
                            let first = result["of"]
                                .as_array()
                                .and_then(|rows| rows.first())
                                .cloned()
                                .unwrap_or(left);
                            result["of"] = json!([first, literal("number", if op == "div" {1} else {0})]);
                        }
                        if op == "div" { result["round"] = json!("floor"); }
                        result
                    }
                };
                if let Some((parent, field)) = &root_owned {
                    parent.edit(s, |p| p[*field] = change(&p[*field]));
                } else {
                    place.edit(s, |p| *p = change(p));
                }
            }));
        let store = {
            let site = site.clone();
            let root = root.map(|(p, field)| (p.clone(), field));
            move |s: &mut Studio, value: Value| {
                if let Some((p, field)) = &root {
                    p.field(s, field, value);
                } else {
                    site.edit(s, |p| *p = value);
                }
            }
        };
        match form {
            "number" if kind == "number" => {
                let number = node
                    .as_i64()
                    .or_else(|| node["lit"].as_i64())
                    .unwrap_or(default);
                let range = match root.map(|(_, field)| field) {
                    Some("count") => 1..=100,
                    _ => -9_007_199_254_740_991..=9_007_199_254_740_991,
                };
                panel = panel.child(pickers::number(
                    self.k,
                    self.s,
                    &site.key("number"),
                    title,
                    number,
                    range,
                    move |s, next| store(s, literal("number", next)),
                ));
            }
            "boolean" if kind == "boolean" => {
                let current = node
                    .as_bool()
                    .or_else(|| node["lit"].as_bool())
                    .unwrap_or(true);
                panel = panel.child(chooser(
                    self.s,
                    self.k,
                    &site.key("boolean"),
                    title,
                    &choices(&[("true", "Yes"), ("false", "No")]),
                    if current { "true" } else { "false" },
                    move |s, pick| store(s, json!({"lit":pick == "true", "type":"boolean"})),
                ));
            }
            "ref" => {
                let now = through(node, "ref");
                let tables: Vec<String> = (self.definitions("resources"))
                    .filter(|row| row["each"] == true)
                    .map(|row| format!("resource.{}", pid(row)))
                    .collect();
                let named = tables.iter().any(|id| id == now);
                let keep = store.clone();
                panel = panel.child(chooser(
                    self.s,
                    self.k,
                    &site.key("reference"),
                    "Value",
                    &refs,
                    now,
                    move |s, id| {
                        let mut next = json!({"ref": id});
                        if tables.iter().any(|table| table == id) {
                            next["by"] = json!({"lit": ""});
                        }
                        keep(s, next);
                    },
                ));
                if named || !node["by"].is_null() {
                    let refer = now.to_owned();
                    panel = panel.child(self.which_name(site, &node["by"], known, move |s, by| {
                        store(s, json!({"ref": refer, "by": by}));
                    }));
                }
            }
            "read" => panel = panel.child(self.reading(site, node, known, "read", false)),
            "asked" => panel = panel.child(self.count_of(site, node, known, store)),
            "pieces" => panel = panel.child(self.counts_pieces(site, node, known)),
            "item" => panel = panel.child(self.of_each(site, node, known, kind, store)),
            "graded" => panel = panel.child(self.which_result(site, node, known, store)),
            "pot" => panel = panel.child(self.of_pot(site, node, kind, store)),
            "done" => panel = panel.child(self.counting(site, node, store)),
            "event" => panel = panel.child(self.of_event(site, node, known, kind, store)),
            "picked" => panel = panel.child(self.sum_of(site, node, known, store)),
            "fact" | "after" => {
                let field = if form == "fact" { "fact" } else { "after" };
                let (label, items) = if field == "fact" {
                    ("Fact", facts)
                } else {
                    ("Procedure", procedures)
                };
                panel = panel.child(chooser(
                    self.s,
                    self.k,
                    &site.key("require"),
                    label,
                    &items,
                    through(node, field),
                    move |s, id| store(s, json!({(field):id})),
                ));
            }
            "not" => {
                panel = panel.child(self.expression(
                    site,
                    "not",
                    "Condition",
                    &node["not"],
                    known,
                    "boolean",
                    0,
                ))
            }
            op => {
                let (field, child_kind, variable, minimum) =
                    match op {
                        "all" => ("all", "boolean", true, 1),
                        "any" => ("any", "boolean", true, 1),
                        "add" | "sub" | "mul" | "min" | "max" => ("of", "number", true, 2),
                        "half" => ("of", "number", false, 1),
                        "cap" | "div" | "eq" | "gt" | "lt" | "gte" | "lte" => {
                            ("of", "number", false, 2)
                        }
                        _ => return panel.child(shell::prose(
                            self.k,
                            "This expression is preserved. Choose a supported form to replace it.",
                        )),
                    };
                let args = node[field]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                for (i, operand) in args.iter().enumerate() {
                    let list = site.child(field);
                    let name = if child_kind == "boolean" {
                        "Condition"
                    } else {
                        "Value"
                    };
                    panel = panel.child(self.expr(
                        &list.child(i),
                        operand,
                        &format!("{name} {}", i + 1),
                        known,
                        child_kind,
                        0,
                        None,
                    ));
                    if variable && args.len() > minimum {
                        panel = panel.child(press(
                            self.k,
                            &format!("Remove {} {}", name.to_lowercase(), i + 1),
                            list.child(i).key("remove"),
                            false,
                            move |s| {
                                list.edit(s, |items| {
                                    if let Some(items) =
                                        items.as_array_mut().filter(|items| i < items.len())
                                    {
                                        items.remove(i);
                                    }
                                })
                            },
                        ));
                    }
                }
                if variable || args.len() < minimum {
                    let list = site.clone();
                    panel = panel.child(press(
                        self.k,
                        if child_kind == "boolean" {
                            "Add condition"
                        } else {
                            "Add value"
                        },
                        site.key("operand"),
                        false,
                        move |s| {
                            list.edit(s, |node| {
                                if !node[field].is_array() {
                                    node[field] = json!([]);
                                }
                                node[field]
                                    .as_array_mut()
                                    .unwrap()
                                    .push(literal(child_kind, 0));
                            })
                        },
                    ));
                }
                if matches!(op, "div" | "half") {
                    let place = site.clone();
                    panel = panel.child(chooser(
                        self.s,
                        self.k,
                        &site.key("round"),
                        "Round",
                        &choices(ROUNDING),
                        node["round"].as_str().unwrap_or("floor"),
                        move |s, pick| place.field(s, "round", json!(pick)),
                    ));
                }
            }
        }
        panel
    }
}

impl Editor<'_> {
    fn captures_before(&self, at: usize) -> Bindings {
        let mut known = answers::at_the_start(self.proc);
        for before in self.proc["steps"].as_array().into_iter().flatten().take(at) {
            self.learn(before, &mut known);
        }
        known
    }

    fn result(&self, site: &Site, step: &Value, kind: &'static str, nested: bool) -> El {
        let Some(id) = name_of(step).filter(|id| !id.is_empty()) else {
            return shell::prose(self.k, "This step has no named result.");
        };
        let label = step["label"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| pretty(id));
        let label_site = site.clone();
        let label_key = site.key("label");
        let commit_key = label_key.clone();
        let initial = rune::TextEdit::new(label.clone());
        let draft = self.s.drafts.get(&label_key).unwrap_or(&initial);
        let field = rune_kit::Field::new()
            .label("Result name")
            .control(
                rune_kit::TextInput::new(draft)
                    .label("Result name")
                    .width(None)
                    .on_edit(move |s: &mut Studio| {
                        if !s.drafts.contains_key(&label_key) {
                            s.drafts
                                .insert(label_key.clone(), rune::TextEdit::new(label.clone()));
                        }
                        s.draft_mut(&label_key)
                    })
                    .on_change(move |s: &mut Studio, _| {
                        let name = s
                            .drafts
                            .get(&commit_key)
                            .map(|edit| edit.text.trim().to_string())
                            .unwrap_or_default();
                        if !name.is_empty() {
                            label_site.field(s, "label", json!(name));
                        }
                    })
                    .build(self.k)
                    .key(site.key("result-name")),
            )
            .build(self.k);
        let mut panel = column().child(field);
        let steps = self.proc["steps"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if step["op"] == "set" {
            let mut stores = BTreeMap::new();
            all_steps(steps, &mut |other| {
                if other["op"] == "set" && other["type"].as_str().unwrap_or("number") == kind {
                    if let Some(id) = name_of(other) {
                        stores.insert(
                            id.into(),
                            other["label"]
                                .as_str()
                                .map(str::to_owned)
                                .unwrap_or_else(|| pretty(id)),
                        );
                    }
                }
            });
            let declared = self.proc["outputs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|output| output["type"] == kind);
            for output in declared {
                if let Some(id) = output["name"].as_str() {
                    stores.entry(id.into()).or_insert_with(|| pretty(id));
                }
            }
            if stores.len() > 1 {
                let place = site.clone();
                panel = panel.child(chooser(
                    self.s,
                    self.k,
                    &site.key("destination"),
                    "Store in",
                    &stores.into_iter().collect::<Vec<_>>(),
                    id,
                    move |s, next| {
                        place.edit(s, |node| {
                            node["name"] = json!(next);
                            node.as_object_mut().unwrap().remove("as");
                        })
                    },
                ));
            }
        }
        if nested {
            return panel;
        }
        let output = self.proc["outputs"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| row["name"] == id));
        let root = Site::new(self.s, self.proc, String::new());
        let id = id.to_owned();
        panel.child(pickers::switch(
            self.k,
            "Pass result on from this procedure",
            &site.key("output"),
            output,
            move |s| {
                root.edit(s, |proc| {
                    if !proc["outputs"].is_array() {
                        proc["outputs"] = json!([]);
                    }
                    let outputs = proc["outputs"].as_array_mut().unwrap();
                    if output {
                        outputs.retain(|row| row["name"] != id);
                    } else {
                        outputs.push(json!({"name":id, "type":kind}));
                    }
                });
            },
        ))
    }

    /// Which of the numbers kept by name: one fixed name, or the one an earlier
    /// answer named.
    fn which_name(
        &self,
        site: &Site,
        now: &Value,
        known: &Bindings,
        put: impl Fn(&mut Studio, Value) + Clone + 'static,
    ) -> El {
        let mut rows = choices(&[("", "One name")]);
        rows.extend(
            known
                .iter()
                .filter(|(_, row)| row.kind == "entity")
                .map(|(id, row)| (id.clone(), format!("Earlier answer · {}", row.label))),
        );
        let current = through(now, "ref");
        let pick = put.clone();
        let panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("by"),
            "Which one",
            &rows,
            current,
            move |s, id| {
                let by = if id.is_empty() {
                    json!({"lit": ""})
                } else {
                    json!({"ref": id})
                };
                pick(s, by);
            },
        ));
        if !current.is_empty() {
            return panel;
        }
        let name = now["lit"].as_str().unwrap_or("");
        panel.child(
            self.words(&site.key("by-name"), "Name", name, move |s, name| {
                put(s, json!({"lit": name}));
            }),
        )
    }

    fn adjust(&self, site: &Site, step: &Value, known: &Bindings) -> El {
        let current = through(step, "resource");
        let resource = self
            .definitions("resources")
            .find(|row| pid(row) == current);
        let held = Self::target_key(step);
        let target = held.as_str();
        let allowed = |r: &Value| r["owner"] == "personal" && r["other_write"] == true;
        let may_target = resource.is_some_and(allowed);
        let resources: Vec<_> = self
            .definitions("resources")
            .filter(|r| target == "self" || allowed(r) || pid(r) == current)
            .map(|r| (pid(r), label_of(r)))
            .collect();
        let place = site.clone();
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("resource"),
            "Resource",
            &resources,
            current,
            move |s, id| {
                place.edit(s, |step| {
                    step["resource"] = json!(id);
                    if let Some(step) = step.as_object_mut() {
                        step.remove("by");
                    }
                })
            },
        ));
        if resource.is_some_and(|row| row["each"] == true) || !step["by"].is_null() {
            let place = site.clone();
            panel = panel.child(self.which_name(site, &step["by"], known, move |s, by| {
                place.field(s, "by", by);
            }));
        }
        if resources.is_empty() {
            panel = panel.child(shell::prose(
                self.k,
                "Create a resource in Engine values, then choose it here.",
            ));
        }
        let mut targets = choices(&[("self", "Acting character")]);
        if may_target || target == "other" {
            targets.push(("other".into(), "Selected other character".into()));
        }
        if may_target || target != "self" {
            targets.extend(self.answerers(known));
        }
        let (place, write) = (site.clone(), self.target_node(known));
        panel = panel.child(chooser(
            self.s,
            self.k,
            &site.key("target"),
            "Whose resource",
            &targets,
            target,
            move |s, pick| {
                place.edit(s, |step| {
                    if pick != "self" && may_target {
                        step["target"] = write(pick);
                    } else if pick == "self" {
                        step.as_object_mut().unwrap().remove("target");
                    }
                })
            },
        ));
        if !may_target {
            panel = panel.child(shell::prose(self.k, if target != "self" {
                "Another character cannot change this resource. Choose the acting character or allow other characters to change the resource in Engine values."
            } else {
                "To change another character’s resource, allow that change on a personal resource in Engine values."
            }));
        }
        let field = if step.get("set").is_some() {
            "set"
        } else {
            "amount"
        };
        let place = site.clone();
        panel = panel.child(chooser(
            self.s,
            self.k,
            &site.key("method"),
            "Change",
            &choices(&[("amount", "Add or subtract"), ("set", "Set balance")]),
            field,
            move |s, next| {
                if next != field {
                    place.edit(s, |step| {
                        step.as_object_mut().unwrap().remove(field);
                        step[next] = literal("number", 0);
                    });
                }
            },
        ));
        panel.child(self.expression(
            site,
            field,
            if field == "set" {
                "New balance"
            } else {
                "Change by"
            },
            &step[field],
            known,
            "number",
            0,
        ))
    }

    fn step(&self, site: &Site, step: &Value, known: &Bindings, nested: bool) -> Option<El> {
        let op = through(step, "op");
        let mut panel = column().key(site.key("editor"));
        let place = site.clone();
        match op {
            "roll" => {
                if nested && step.get("instrument").is_none() {
                    panel = panel.child(pickers::number(
                        self.k,
                        self.s,
                        &site.key("sides"),
                        "Die sides",
                        step["sides"].as_i64().unwrap_or(10),
                        2..=1000,
                        move |s, n| place.field(s, "sides", json!(n)),
                    ));
                }
                panel = panel.child(self.expression(
                    site,
                    "count",
                    "Dice count",
                    &step["count"],
                    known,
                    "number",
                    1,
                ));
                if step.get("instrument").is_none() {
                    let mode = step["mode"].as_str().unwrap_or("sum");
                    let modes = choices(&[
                        ("sum", "Sum"),
                        ("highest", "Highest face"),
                        ("lowest", "Lowest face"),
                        ("successes", "Count successes"),
                        ("pool", "Dice pool"),
                    ]);
                    let place = site.clone();
                    panel = panel.child(chooser(
                        self.s,
                        self.k,
                        &site.key("mode"),
                        "Score dice by",
                        &modes,
                        mode,
                        move |s, next| {
                            place.edit(s, |node| {
                                node["mode"] = json!(next);
                                if next == "successes" {
                                    if node.get("success_at").is_none() {
                                        node["success_at"] = literal("number", 6);
                                    }
                                } else if let Some(row) = node.as_object_mut() {
                                    row.remove("success_at");
                                    row.remove("cancel_ones");
                                    row.remove("botch");
                                }
                            })
                        },
                    ));
                    if mode == "successes" {
                        let threshold = step
                            .get("success_at")
                            .cloned()
                            .unwrap_or_else(|| literal("number", 6));
                        panel = panel.child(self.expression(
                            site,
                            "success_at",
                            "Success on",
                            &threshold,
                            known,
                            "number",
                            6,
                        ));
                        let place = site.clone();
                        panel = panel.child(pickers::switch(
                            self.k,
                            "Ones cancel successes",
                            &site.key("cancel-ones"),
                            step["cancel_ones"] == true,
                            move |s| {
                                place.edit(s, |node| {
                                    node["cancel_ones"] = json!(node["cancel_ones"] != true);
                                })
                            },
                        ));
                        let place = site.clone();
                        panel = panel.child(pickers::switch(
                            self.k,
                            "A pool of ones with no success is a botch",
                            &site.key("botch"),
                            step["botch"] == true,
                            move |s| {
                                place.edit(s, |node| {
                                    node["botch"] = json!(node["botch"] != true);
                                })
                            },
                        ));
                    }
                    let keep = step["keep"].as_str().unwrap_or("");
                    let place = site.clone();
                    panel = panel.child(chooser(
                        self.s,
                        self.k,
                        &site.key("keep"),
                        "Keep faces",
                        &choices(&[
                            ("", "Every face"),
                            ("highest", "Highest faces"),
                            ("lowest", "Lowest faces"),
                        ]),
                        keep,
                        move |s, next| {
                            place.edit(s, |node| {
                                if next.is_empty() {
                                    if let Some(row) = node.as_object_mut() {
                                        row.remove("keep");
                                        row.remove("keep_n");
                                    }
                                } else {
                                    node["keep"] = json!(next);
                                    if node.get("keep_n").is_none() {
                                        node["keep_n"] = json!(1);
                                    }
                                }
                            })
                        },
                    ));
                    if matches!(keep, "highest" | "lowest") {
                        let place = site.clone();
                        panel = panel.child(pickers::number(
                            self.k,
                            self.s,
                            &site.key("keep-n"),
                            "Faces to keep",
                            step["keep_n"].as_i64().unwrap_or(1),
                            1..=100,
                            move |s, n| place.field(s, "keep_n", json!(n)),
                        ));
                    }
                }
                if let Some(against) = step.get("against") {
                    panel = panel.child(self.expression(
                        site,
                        "against",
                        "Difficulty",
                        against,
                        known,
                        "number",
                        1,
                    ));
                    let place = site.clone();
                    panel = panel.child(press(
                        self.k,
                        "Remove difficulty",
                        site.key("remove-difficulty"),
                        false,
                        move |s| {
                            place.edit(s, |node| {
                                node.as_object_mut().unwrap().remove("against");
                            })
                        },
                    ));
                } else {
                    let place = site.clone();
                    panel = panel.child(press(
                        self.k,
                        "Compare roll to a difficulty",
                        site.key("add-difficulty"),
                        false,
                        move |s| place.field(s, "against", literal("number", 1)),
                    ));
                }
                panel = panel.child(self.result(site, step, "number", nested));
            }
            "read" => {
                panel = panel
                    .child(self.reading(site, step, known, "roll", true))
                    .child(self.result(site, step, "number", nested));
            }
            "compare" => {
                panel = panel
                    .child(self.expression(
                        site,
                        "left",
                        "Left value",
                        &step["left"],
                        known,
                        "number",
                        0,
                    ))
                    .child(self.expression(
                        site,
                        "right",
                        "Right value",
                        &step["right"],
                        known,
                        "number",
                        0,
                    ))
                    .child(pickers::switch(
                        self.k,
                        "Lower value wins",
                        &site.key("lower-wins"),
                        step["lower_wins"] == true,
                        move |s| {
                            place.edit(s, |node| {
                                node["lower_wins"] = json!(node["lower_wins"] != true)
                            })
                        },
                    ))
                    .child(self.result(site, step, "number", nested));
            }
            "set" => {
                let kind = step["type"].as_str().unwrap_or("number");
                let kind = match kind {
                    "number" => "number",
                    "boolean" => "boolean",
                    _ => return None,
                };
                panel = panel
                    .child(chooser(
                        self.s,
                        self.k,
                        &site.key("type"),
                        "Result type",
                        &choices(&[("number", "Number"), ("boolean", "Yes or no")]),
                        kind,
                        move |s, next| {
                            if kind != next {
                                place.edit(s, |node| {
                                    node["type"] = json!(next);
                                    node["value"] = literal(next, 0);
                                })
                            }
                        },
                    ))
                    .child(self.expression(site, "value", "Value", &step["value"], known, kind, 0))
                    .child(self.result(site, step, kind, nested));
            }
            "adjust" if step.get("track").is_none() => {
                panel = panel.child(self.adjust(site, step, known))
            }
            "advance" => {
                let current = through(step, "track");
                let tracks: Vec<_> = self
                    .definitions("tracks")
                    .map(|row| (pid(row), label_of(row)))
                    .collect();
                let place = site.clone();
                panel = panel.child(chooser(
                    self.s,
                    self.k,
                    &site.key("track"),
                    "Track",
                    &tracks,
                    current,
                    move |s, id| place.field(s, "track", json!(id)),
                ));
                if tracks.is_empty() {
                    panel = panel.child(shell::prose(
                        self.k,
                        "Create a track in Engine values, then choose it here.",
                    ));
                }
                panel = panel.child(self.expression(
                    site,
                    "amount",
                    "Advance by",
                    &step["amount"],
                    known,
                    "number",
                    1,
                ));
            }
            "branch" => {
                panel = panel.child(self.expression(
                    site,
                    "when",
                    "Branch when",
                    &step["when"],
                    known,
                    "boolean",
                    0,
                ));
                for (field, title) in [("then", "When true"), ("else", "When false")] {
                    panel = panel.child(self.list(site, step, field, title, known));
                }
            }
            "commit" => {
                panel = panel.child(shell::prose(
                    self.k,
                    "Commit stores the changes made so far.",
                ))
            }
            _ => return None,
        }
        Some(panel)
    }
}

fn next_result(proc: &Value) -> String {
    let mut used = BTreeSet::new();
    if let Some(steps) = proc["steps"].as_array() {
        all_steps(steps, &mut |step| {
            if let Some(name) = name_of(step) {
                used.insert(name.to_owned());
            }
        });
    }
    for row in proc["outputs"].as_array().into_iter().flatten() {
        if let Some(name) = row["name"].as_str() {
            used.insert(name.to_owned());
        }
    }
    (1..)
        .map(|i| format!("result_{i}"))
        .find(|id| !used.contains(id))
        .unwrap()
}

pub(super) fn inspector(s: &Studio, k: &Kit, proc: &Value, at: usize, step: &Value) -> El {
    let controls = author::step_controls(s, k, at, step);
    if !s.book_editable() {
        return controls;
    }
    let editor = Editor::new(s, k, proc, false);
    let site = Site::new(s, proc, format!("/steps/{at}"));
    let fields = editor.whole(&site, step, &editor.captures_before(at), false);
    // Keep the existing step editor. Wave 3 adds expression controls beside it.
    column().child(controls).child(fields)
}

/// What the steps before this one leave behind, for the pile controls.
pub(super) fn earlier(s: &Studio, k: &Kit, proc: &Value, at: usize) -> Vec<Earlier> {
    earlier_of(&Editor::new(s, k, proc, false).captures_before(at))
}

/// A result an earlier step left: its id, its name and its kind.
pub(super) type Earlier = (String, String, &'static str);

fn earlier_of(known: &Bindings) -> Vec<Earlier> {
    known
        .iter()
        .map(|(id, row)| (id.clone(), row.label.clone(), row.kind))
        .collect()
}

pub(super) fn add_controls(s: &Studio, k: &Kit, proc: &Value) -> El {
    let editor = Editor::new(s, k, proc, false);
    let site = Site::new(s, proc, String::new());
    editor.adder(
        &site.key("add-step"),
        "Any step",
        &editor.captures_before(usize::MAX),
        add_step,
    )
}

/// The editor for a value or a rule that belongs to the book, not to one action.
/// `path` names the row that holds it.
pub(super) fn rule_at(
    s: &Studio,
    k: &Kit,
    path: &str,
    (field, title): (&'static str, &str),
    node: &Value,
    kind: &'static str,
) -> El {
    rule_about(s, k, path, (field, title), node, kind, false)
}

/// The same, for a rule that looks at one character after another when `each` is on.
pub(super) fn rule_about(
    s: &Studio,
    k: &Kit,
    path: &str,
    (field, title): (&'static str, &str),
    node: &Value,
    kind: &'static str,
    each: bool,
) -> El {
    if !s.book_editable() {
        return column();
    }
    let site = Site {
        procedure: BOOK.into(),
        prefix: format!("w3-{}-", s.book.as_deref().unwrap_or("")),
        path: format!("/{path}"),
    };
    let none = Value::Null;
    let editor = Editor::new(s, k, &none, false);
    let known = match each {
        true => compose::each(&Bindings::new(), "seat", ""),
        false => Bindings::new(),
    };
    editor.expression(&site, field, title, node, &known, kind, 0)
}

/// A number kept under a name the author's own rows give it, such as a balance.
pub(super) fn number_under(s: &Studio, k: &Kit, path: &str, title: &str, node: &Value) -> El {
    if !s.book_editable() {
        return column();
    }
    let site = Site {
        procedure: BOOK.into(),
        prefix: format!("w3-{}-", s.book.as_deref().unwrap_or("")),
        path: format!("/{path}"),
    };
    let none = Value::Null;
    let editor = Editor::new(s, k, &none, false);
    editor.expr(&site, node, title, &Bindings::new(), "number", 0, None)
}

pub(super) use answers::played_in_answer;
pub(super) use memory::to_finish;

pub(super) fn availability(s: &Studio, k: &Kit, proc: &Value) -> El {
    let mut panel = column();
    if !s.book_editable() || proc["reference"] == true {
        return panel;
    }
    let site = Site::new(s, proc, String::new());
    panel = panel.child(paper::label(k, "Availability rule"));
    if let Some(node) = proc.get("available").filter(|node| !node.is_null()) {
        panel = panel.child(Editor::new(s, k, proc, true).expression(
            &site,
            "available",
            "Offer only when",
            node,
            &answers::at_the_start(proc),
            "boolean",
            0,
        ));
        panel.child(press(
            k,
            "Remove availability rule",
            site.key("clear-availability"),
            false,
            move |s| {
                site.edit(s, |proc| {
                    proc.as_object_mut().unwrap().remove("available");
                })
            },
        ))
    } else {
        panel.child(press(
            k,
            "Add an availability rule",
            site.key("add-availability"),
            false,
            move |s| site.field(s, "available", literal("boolean", 0)),
        ))
    }
}
