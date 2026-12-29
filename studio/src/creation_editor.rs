//! How this ruleset makes a character: the form a player fills in, what each
//! choice gives, and the numbers that follow.
//!
//! Every control writes the book's `creation` section. The Rust core reads it,
//! checks it and says what to repair. This page never decides a rule.

use enedi_core::creation_plan;
use rune::{El, TextEdit, col, row};
use rune_kit::{Button, ButtonVariant, Kit};
use serde_json::{Map, Value, json};

use crate::model::{Book, Studio};
use crate::{paper, pickers, shell};

const KINDS: &[(&str, &str)] = &[
    ("fields", "Questions"),
    ("ratings", "Ratings with points to spend"),
    ("picks", "Pick several from a list"),
    ("list", "A list the player writes"),
    ("derived", "Numbers worked out"),
    ("rules", "Things that must be true"),
];
const ANSWERS: &[(&str, &str)] = &[
    ("text", "A few words"),
    ("longtext", "A paragraph"),
    ("choice", "One of these"),
    ("number", "A number"),
];
const GIFTS: &[(&str, &str)] = &[
    ("by", "Add to a number"),
    ("set", "Set a value"),
    ("add", "Add a line to a list"),
];
/// How a formula is made. Each one starts with something an author can change.
const FORMULAS: &[(&str, &str)] = &[
    ("lit", "A fixed value"),
    ("ref", "Something on the sheet"),
    ("calc", "A sum or comparison"),
    ("has", "Whether a list has something"),
    ("count", "How many are in a list"),
    ("sum", "The total of some ratings"),
    ("if", "One or the other"),
    ("all", "All of these"),
    ("any", "Any of these"),
    ("not", "The opposite"),
    ("die", "A die with a bonus"),
    ("look", "Looked up in a table"),
    ("text", "Words run together"),
    ("lines", "Several lines as one list"),
];
const SUMS: &[(&str, &str)] = &[
    ("add", "Add"),
    ("sub", "Take away"),
    ("mul", "Multiply"),
    ("div", "Divide"),
    ("half", "Half of"),
    ("min", "The smallest"),
    ("max", "The largest"),
    ("cap", "No more than"),
    ("eq", "Is the same as"),
    ("gt", "Is more than"),
    ("gte", "Is at least"),
    ("lt", "Is less than"),
    ("lte", "Is at most"),
    ("in", "Is one of"),
];
const ROUNDS: &[(&str, &str)] = &[
    ("floor", "Down"),
    ("ceil", "Up"),
    ("nearest", "To the nearest"),
];

fn own(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(id, label)| ((*id).into(), (*label).into()))
        .collect()
}

fn word<'a>(node: &'a Value, key: &str) -> &'a str {
    node[key].as_str().unwrap_or_default()
}

fn list<'a>(node: &'a Value, key: &str) -> &'a [Value] {
    node[key].as_array().map_or(&[], Vec::as_slice)
}

/// Put a value at a path, making what holds it. `None` takes it out.
fn put(node: &mut Value, path: &[&str], value: Option<Value>) {
    let Some((first, rest)) = path.split_first() else {
        *node = value.unwrap_or_default();
        return;
    };
    if let (Ok(at), true) = (first.parse::<usize>(), node.is_array() || node.is_null()) {
        if node.is_null() {
            *node = json!([]);
        }
        let Some(rows) = node.as_array_mut() else {
            return;
        };
        match (rest.is_empty(), value) {
            (true, Some(value)) if at < rows.len() => rows[at] = value,
            (true, Some(value)) => rows.push(value),
            (true, None) if at < rows.len() => {
                rows.remove(at);
            }
            (true, None) => {}
            (false, value) => {
                if let Some(row) = rows.get_mut(at) {
                    put(row, rest, value);
                }
            }
        }
        return;
    }
    if !node.is_object() {
        *node = json!({});
    }
    let Some(map) = node.as_object_mut() else {
        return;
    };
    match (rest.is_empty(), value) {
        (true, Some(value)) => {
            map.insert((*first).into(), value);
        }
        (true, None) => {
            map.remove(*first);
        }
        (false, value) => put(map.entry(*first).or_insert(Value::Null), rest, value),
    }
}

fn write(s: &mut Studio, path: &str, value: Option<Value>) {
    if !s.book_editable() {
        return;
    }
    let Some(id) = s.book.clone() else { return };
    let Some(book) = s.books.iter_mut().find(|book| book.id == id) else {
        return;
    };
    let steps: Vec<&str> = path.split('/').filter(|step| !step.is_empty()).collect();
    put(&mut book.creation, &steps, value);
    s.dirty = true;
}

/// A row came, went or moved, so what was being typed belongs somewhere else.
fn rewrite(s: &mut Studio, path: &str, value: Option<Value>) {
    write(s, path, value);
    s.drafts.retain(|key, _| !key.starts_with("@making:"));
}

fn key(path: &str) -> String {
    format!("making-{}", path.replace('/', "-"))
}

fn typed(s: &Studio, k: &Kit, path: &str, label: &str, value: &str) -> El {
    let draft = format!("@making:{}:{path}", s.book.as_deref().unwrap_or(""));
    let start = TextEdit::new(value);
    let edit = s.drafts.get(&draft).unwrap_or(&start);
    let (edit_key, read_key, first, at) =
        (draft.clone(), draft, value.to_string(), path.to_string());
    rune_kit::Field::new()
        .label(label)
        .control(
            rune_kit::TextInput::new(edit)
                .label(label)
                .width(None)
                .on_edit(move |s: &mut Studio| {
                    if !s.drafts.contains_key(&edit_key) {
                        s.drafts.insert(edit_key.clone(), TextEdit::new(&first));
                    }
                    s.draft_mut(&edit_key)
                })
                .on_change(move |s: &mut Studio, _| {
                    let text = s.drafts.get(&read_key).map(|edit| edit.text.clone());
                    let text = text.unwrap_or_default();
                    write(s, &at, (!text.trim().is_empty()).then(|| json!(text)));
                })
                .build(k)
                .key(key(path)),
        )
        .build(k)
}

fn press(k: &Kit, label: &str, key: String, on_press: impl Fn(&mut Studio) + 'static) -> El {
    // In a row, so the button is as wide as its words.
    row().child(
        Button::new(label)
            .variant(ButtonVariant::Outline)
            .on_press(on_press)
            .build(k)
            .key(key)
            .press_on_return(),
    )
}

fn remove(k: &Kit, path: &str, what: &str) -> El {
    let at = path.to_string();
    press(
        k,
        &format!("Remove {what}"),
        format!("{}-remove", key(path)),
        move |s| rewrite(s, &at, None),
    )
}

fn inset() -> El {
    col()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .pl(12.0)
        .border_sides([0.0, 0.0, 0.0, 2.0], shell::brass())
}

fn switch(k: &Kit, path: &str, label: &str, on: bool, off: Value, yes: Value) -> El {
    let at = path.to_string();
    pickers::switch(k, label, &key(path), on, move |s| {
        let next = if on { off.clone() } else { yes.clone() };
        write(s, &at, (!next.is_null()).then_some(next));
    })
}

/// Everything a formula may read, by where the sheet keeps it.
struct Known {
    values: Vec<(String, String)>,
    lists: Vec<(String, String)>,
    rated: Vec<(String, String)>,
}

fn known(plan: &Value) -> Known {
    let mut out = Known {
        values: Vec::new(),
        lists: Vec::new(),
        rated: Vec::new(),
    };
    fn keep(rows: &mut Vec<(String, String)>, id: &str, label: &str) {
        if !id.is_empty() && !rows.iter().any(|(have, _)| have == id) {
            let label = match label {
                "" => title(&id.replace(['_', '.'], " ")),
                label => label.into(),
            };
            rows.push((id.into(), label));
        }
    }
    for part in list(plan, "sections") {
        let (at, title) = (word(part, "key"), word(part, "title"));
        for field in list(part, "fields") {
            keep(&mut out.values, word(field, "key"), word(field, "label"));
        }
        match word(part, "kind") {
            "ratings" => {
                keep(&mut out.rated, at, title);
                keep(&mut out.lists, at, title);
                for item in list(part, "items") {
                    let name = word(item, "name");
                    keep(&mut out.values, &format!("{at}.{name}"), name);
                }
            }
            "picks" | "list" => keep(&mut out.lists, at, title),
            "derived" => {
                for item in list(part, "items") {
                    keep(&mut out.values, word(item, "key"), word(item, "label"));
                }
            }
            _ => {}
        }
    }
    for id in plan["starts"].as_object().into_iter().flat_map(Map::keys) {
        keep(&mut out.values, id, "");
    }
    out
}

impl Known {
    fn label(&self, id: &str) -> String {
        [&self.values, &self.lists, &self.rated]
            .into_iter()
            .flatten()
            .find(|(have, _)| have == id)
            .map_or_else(|| title(id), |(_, label)| label.clone())
    }

    /// A formula in one plain line, so a page of them can be read before any
    /// is opened.
    fn say(&self, node: &Value) -> String {
        let kind = kind_of(node);
        let held = |key: &str| self.label(word(node, key));
        let each = |key: &str| -> Vec<String> {
            list(node, key).iter().map(|row| self.say(row)).collect()
        };
        match kind {
            "ref" => held("ref"),
            "has" => format!("{} has {}", held("has"), word(node, "name")),
            "count" => format!("how many {}", held("count")),
            "sum" => format!("the total of {}", held("sum")),
            "if" => format!(
                "{} if {}, otherwise {}",
                self.say(&node["then"]),
                self.say(&node["if"]),
                self.say(&node["else"])
            ),
            "all" => each("all").join(" and "),
            "any" => each("any").join(" or "),
            "not" => format!("not ({})", self.say(&node["not"])),
            "die" => format!("{} + {}", self.say(&node["die"]), self.say(&node["plus"])),
            "look" => format!(
                "from a table of {} rows, by {}",
                list(node, "rows").len(),
                self.say(&node["look"])
            ),
            "text" => each("text").join(""),
            "lines" => each("lines").join(", "),
            "calc" => {
                let of = each("of");
                let first = of.first().cloned().unwrap_or_default();
                let rest = of.get(1..).unwrap_or_default().join(", ");
                match word(node, "calc") {
                    "add" => of.join(" + "),
                    "sub" => of.join(" − "),
                    "mul" => of.join(" × "),
                    "div" => of.join(" ÷ "),
                    "half" => format!("half of {first}"),
                    "min" => format!("the smallest of {}", of.join(", ")),
                    "max" => format!("the largest of {}", of.join(", ")),
                    "cap" => format!("{first}, no more than {rest}"),
                    how => {
                        let how = SUMS.iter().find(|(id, _)| *id == how);
                        let how = how.map_or("", |(_, label)| *label).to_lowercase();
                        format!("{first} {how} {rest}")
                    }
                }
            }
            _ => shown(node.get("lit").unwrap_or(node)),
        }
    }
}

fn shown(held: &Value) -> String {
    match held {
        Value::String(text) => text.clone(),
        Value::Bool(yes) => if *yes { "yes" } else { "no" }.into(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Parts of the page that are folded away keep which of them are open here.
fn unfold(s: &mut Studio, path: &str, open: bool) {
    let key = format!("@making-open:{path}");
    if open {
        s.drafts.insert(key, TextEdit::new(""));
    } else {
        s.drafts.remove(&key);
    }
}

fn unfolded(s: &Studio, path: &str) -> bool {
    s.drafts.contains_key(&format!("@making-open:{path}"))
}

fn fold(s: &Studio, k: &Kit, path: &str, words: &str) -> El {
    let (open, to) = (unfolded(s, path), path.to_string());
    let mark = if open { "▾" } else { "▸" };
    press(
        k,
        &format!("{mark} {words}"),
        format!("{}-open", key(path)),
        move |s| unfold(s, &to, !open),
    )
}

/// The dice that fill in a rating or an answer.
fn blank_dice() -> Value {
    json!({"count": {"lit": 3}, "sides": {"lit": 6}, "plus": {"lit": 0}})
}

fn kind_of(node: &Value) -> &'static str {
    let found = FORMULAS
        .iter()
        .find(|(id, _)| node.is_object() && !node[*id].is_null());
    found.map_or("lit", |(id, _)| id)
}

fn blank(kind: &str, known: &Known) -> Value {
    let first = |rows: &[(String, String)]| rows.first().map_or("", |row| &row.0).to_string();
    match kind {
        "ref" => json!({"ref": first(&known.values)}),
        "calc" => json!({"calc": "add", "of": [{"lit": 1}, {"lit": 1}]}),
        "has" => json!({"has": first(&known.lists), "name": ""}),
        "count" => json!({"count": first(&known.lists)}),
        "sum" => json!({"sum": first(&known.rated)}),
        "if" => json!({"if": {"calc": "gte", "of": [{"lit": 1}, {"lit": 1}]},
                       "then": {"lit": 1}, "else": {"lit": 0}}),
        "all" | "any" => json!({kind: [{"calc": "gte", "of": [{"lit": 1}, {"lit": 1}]}]}),
        "not" => json!({"not": {"calc": "eq", "of": [{"lit": 1}, {"lit": 1}]}}),
        "die" => json!({"die": {"lit": "1d6"}, "plus": {"lit": 0}}),
        "look" => json!({"look": {"ref": first(&known.values)},
                         "rows": [{"at": 1, "use": {"lit": 0}}], "else": {"lit": 0}}),
        "text" => json!({"text": [{"lit": "Words"}]}),
        "lines" => json!({"lines": [{"lit": "A line"}]}),
        _ => json!({"lit": 0}),
    }
}

struct Page<'a, 'b> {
    s: &'a Studio,
    k: &'a Kit,
    layer: &'a mut Vec<El>,
    known: &'b Known,
}

impl Page<'_, '_> {
    fn pick(&mut self, path: &str, label: &str, rows: &[(String, String)], now: &str) -> El {
        let at = path.to_string();
        let (k, s) = (self.k, self.s);
        pickers::select(
            k,
            self.layer,
            s,
            &key(path),
            label,
            rows,
            now,
            move |s, id| {
                rewrite(s, &at, Some(json!(id)));
            },
        )
    }

    fn words(&self, path: &str, label: &str, held: &Value) -> El {
        let name = path.rsplit('/').next().unwrap_or(path);
        typed(self.s, self.k, path, label, word(held, name))
    }

    /// Where the sheet keeps something. Studio names it, so it is folded away.
    fn kept(&self, path: &str, held: &Value) -> El {
        let now = word(held, "key");
        let words = if now.is_empty() {
            "Name it on the sheet".into()
        } else {
            format!("On the sheet this is {now}")
        };
        let mut body = col()
            .w_full()
            .gap(8.0)
            .child(fold(self.s, self.k, path, &words));
        if unfolded(self.s, path) {
            body = body.child(self.words(path, "Kept on the sheet as", held));
        }
        body
    }

    /// A value that may be fixed or worked out from the sheet. One made of
    /// other values shows as a sentence until it is opened.
    fn formula(&mut self, path: &str, label: &str, node: &Value) -> El {
        let kind = kind_of(node);
        if !matches!(kind, "lit" | "ref") {
            let mut line = format!("{label}: {}", self.known.say(node));
            if line.chars().count() > 96 {
                line = line.chars().take(95).chain(['…']).collect();
            }
            let head = fold(self.s, self.k, path, &line);
            let mut body = col().w_full().min_w(0.0).gap(8.0).child(head);
            if unfolded(self.s, path) {
                body = body.child(self.workings(path, label, node, kind));
            }
            return body;
        }
        self.workings(path, label, node, kind)
    }

    fn workings(&mut self, path: &str, label: &str, node: &Value, kind: &str) -> El {
        let (k, s, at) = (self.k, self.s, path.to_string());
        let starts: Vec<(&str, Value)> = FORMULAS
            .iter()
            .map(|(id, _)| (*id, blank(id, self.known)))
            .collect();
        let chooser = pickers::select(
            k,
            self.layer,
            s,
            &format!("{}-how", key(path)),
            label,
            &own(FORMULAS),
            kind,
            move |s, id| {
                let next = starts.iter().find(|(have, _)| *have == id);
                rewrite(s, &at, next.map(|(_, value)| value.clone()));
                unfold(s, &at, true);
            },
        );
        let mut body = inset().child(chooser);
        let under = |part: &str| format!("{path}/{part}");
        match kind {
            "ref" => {
                let rows = self.known.values.clone();
                body =
                    body.child(self.pick(&under("ref"), "What to read", &rows, word(node, "ref")));
            }
            "has" => {
                let rows = self.known.lists.clone();
                body = body
                    .child(self.pick(&under("has"), "List", &rows, word(node, "has")))
                    .child(self.words(&under("name"), "Has", node));
            }
            "count" => {
                let rows = self.known.lists.clone();
                body = body.child(self.pick(&under("count"), "List", &rows, word(node, "count")));
            }
            "sum" => {
                let rows = self.known.rated.clone();
                body = body.child(self.pick(&under("sum"), "Ratings", &rows, word(node, "sum")));
            }
            "calc" => {
                body = body.child(self.pick(&under("calc"), "How", &own(SUMS), word(node, "calc")));
                if matches!(word(node, "calc"), "div" | "half") {
                    let now = Some(word(node, "round")).filter(|now| !now.is_empty());
                    let now = now.unwrap_or("floor");
                    body = body.child(self.pick(&under("round"), "Round", &own(ROUNDS), now));
                }
                body = body.child(self.several(&under("of"), list(node, "of"), "value"));
            }
            "all" | "any" => {
                body = body.child(self.several(&under(kind), list(node, kind), "condition"));
            }
            "not" => body = body.child(self.formula(&under("not"), "This", &node["not"])),
            "if" => {
                for (part, label) in [("if", "When"), ("then", "Use"), ("else", "Otherwise use")] {
                    body = body.child(self.formula(&under(part), label, &node[part]));
                }
            }
            "die" => {
                for (part, label) in [("die", "Die"), ("plus", "Bonus")] {
                    body = body.child(self.formula(&under(part), label, &node[part]));
                }
            }
            "text" | "lines" => {
                body = body.child(self.several(&under(kind), list(node, kind), "piece"));
            }
            "look" => {
                body = body
                    .child(self.formula(&under("look"), "Look up", &node["look"]))
                    .child(paper::support(
                        self.k,
                        "A number uses the last row it has reached. A word uses the row with that word.",
                    ));
                let rows = list(node, "rows");
                for (at, held) in rows.iter().enumerate() {
                    let path = format!("{path}/rows/{at}");
                    body = body
                        .child(
                            inset()
                                .child(self.literal(&format!("{path}/at"), "From, or word", held))
                                .child(self.formula(&format!("{path}/use"), "Use", &held["use"])),
                        )
                        .child(remove(self.k, &path, "this row"));
                }
                let next = rows.last().and_then(|row| row["at"].as_i64());
                let (to, next) = (
                    format!("{path}/rows/{}", rows.len()),
                    next.map_or(json!(""), |at| json!(at + 1)),
                );
                body = body
                    .child(press(
                        self.k,
                        "Add a row",
                        format!("{}-row", key(path)),
                        move |s| rewrite(s, &to, Some(json!({"at": next, "use": {"lit": 0}}))),
                    ))
                    .child(self.formula(&under("else"), "When no row fits", &node["else"]));
            }
            _ => body = body.child(self.fixed(path, node)),
        }
        body
    }

    /// What one row of a table answers to: a number or a word.
    fn literal(&self, path: &str, label: &str, held: &Value) -> El {
        let draft = format!("@making:{}:{path}", self.s.book.as_deref().unwrap_or(""));
        let first = shown(&held["at"]);
        let start = TextEdit::new(&first);
        let edit = self.s.drafts.get(&draft).unwrap_or(&start);
        let (edit_key, read_key, at) = (draft.clone(), draft, path.to_string());
        rune_kit::Field::new()
            .label(label)
            .control(
                rune_kit::TextInput::new(edit)
                    .label(label)
                    .width(None)
                    .on_edit(move |s: &mut Studio| {
                        if !s.drafts.contains_key(&edit_key) {
                            s.drafts.insert(edit_key.clone(), TextEdit::new(&first));
                        }
                        s.draft_mut(&edit_key)
                    })
                    .on_change(move |s: &mut Studio, _| {
                        let text = s.drafts.get(&read_key).map(|edit| edit.text.clone());
                        write(s, &at, Some(plain(&text.unwrap_or_default())));
                    })
                    .build(self.k)
                    .key(key(path)),
            )
            .build(self.k)
    }

    /// Dice the player rolls instead of choosing.
    fn dice(&mut self, path: &str, label: &str, dice: &Value) -> El {
        let on = dice.is_object();
        let mut body = col().w_full().gap(8.0).child(switch(
            self.k,
            path,
            label,
            on,
            Value::Null,
            blank_dice(),
        ));
        if on {
            for (part, label) in [("count", "Dice"), ("sides", "Sides"), ("plus", "Add")] {
                body = body.child(self.formula(&format!("{path}/{part}"), label, &dice[part]));
            }
        }
        body
    }

    /// A number, a word, or yes and no. What is typed says which.
    fn fixed(&self, path: &str, node: &Value) -> El {
        let held = node.get("lit").unwrap_or(node);
        let shown = shown(held);
        let draft = format!(
            "@making:{}:{path}/lit",
            self.s.book.as_deref().unwrap_or("")
        );
        let start = TextEdit::new(&shown);
        let edit = self.s.drafts.get(&draft).unwrap_or(&start);
        let (edit_key, read_key, at) = (draft.clone(), draft, path.to_string());
        let label = "Number, words, yes or no";
        rune_kit::Field::new()
            .label(label)
            .control(
                rune_kit::TextInput::new(edit)
                    .label(label)
                    .width(None)
                    .on_edit(move |s: &mut Studio| {
                        if !s.drafts.contains_key(&edit_key) {
                            s.drafts.insert(edit_key.clone(), TextEdit::new(&shown));
                        }
                        s.draft_mut(&edit_key)
                    })
                    .on_change(move |s: &mut Studio, _| {
                        let text = s.drafts.get(&read_key).map(|edit| edit.text.clone());
                        write(
                            s,
                            &at,
                            Some(json!({"lit": plain(&text.unwrap_or_default())})),
                        );
                    })
                    .build(self.k)
                    .key(key(&format!("{path}/lit"))),
            )
            .build(self.k)
    }

    fn several(&mut self, path: &str, rows: &[Value], what: &str) -> El {
        let mut body = col().w_full().gap(8.0);
        for (at, node) in rows.iter().enumerate() {
            let path = format!("{path}/{at}");
            body = body.child(self.formula(&path, &format!("{} {}", title(what), at + 1), node));
            if rows.len() > 1 {
                body = body.child(remove(self.k, &path, what));
            }
        }
        let (to, start) = (
            format!("{path}/{}", rows.len()),
            if what == "value" {
                json!({"lit": 1})
            } else if what == "piece" {
                json!({"lit": "Words"})
            } else {
                blank("not", self.known)
            },
        );
        body.child(press(
            self.k,
            &format!("Add a {what}"),
            format!("{}-add", key(path)),
            move |s| rewrite(s, &to, Some(start.clone())),
        ))
    }

    /// A formula the author may leave out.
    fn maybe(&mut self, path: &str, label: &str, node: &Value, start: Value) -> El {
        let on = !node.is_null();
        let mut body =
            col()
                .w_full()
                .gap(8.0)
                .child(switch(self.k, path, label, on, Value::Null, start));
        if on {
            body = body.child(self.formula(path, label, node));
        }
        body
    }

    fn gifts(&mut self, path: &str, rows: &[Value]) -> El {
        let mut body = col().w_full().gap(8.0);
        for (at, gift) in rows.iter().enumerate() {
            let path = format!("{path}/{at}");
            let how = GIFTS
                .iter()
                .find(|(id, _)| !gift[*id].is_null())
                .map_or("by", |(id, _)| *id);
            let (to, held) = (path.clone(), word(gift, "key").to_string());
            let chooser = pickers::select(
                self.k,
                self.layer,
                self.s,
                &format!("{}-how", key(&path)),
                "Gives",
                &own(GIFTS),
                how,
                move |s, id| {
                    let value = if id == "add" {
                        json!("")
                    } else {
                        json!({"lit": 1})
                    };
                    rewrite(s, &to, Some(json!({"key": held, id: value})));
                },
            );
            body = body
                .child(chooser)
                .child(self.to_what(&path, word(gift, "key"), how));
            body = body.child(if how == "add" {
                self.words(&format!("{path}/add"), "Line to add", gift)
            } else {
                self.formula(&format!("{path}/{how}"), "Amount", &gift[how])
            });
            if how == "by" {
                body = body.child(self.start_of(word(gift, "key")));
            }
            body = body.child(remove(self.k, &path, "this gift"));
        }
        let to = format!("{path}/{}", rows.len());
        body.child(press(
            self.k,
            "Give something",
            format!("{}-add", key(path)),
            move |s| rewrite(s, &to, Some(json!({"key": "", "by": {"lit": 1}}))),
        ))
    }

    /// Pick what a gift changes by its name, or name something new.
    fn to_what(&mut self, path: &str, now: &str, how: &str) -> El {
        let mut rows = if how == "add" {
            self.known.lists.clone()
        } else {
            self.known.values.clone()
        };
        if !now.is_empty() && !rows.iter().any(|(id, _)| id == now) {
            rows.push((now.into(), self.known.label(now)));
        }
        let (at, label) = (
            format!("{path}/key"),
            if how == "add" { "To the list" } else { "To" },
        );
        let mut body = col().w_full().gap(8.0);
        if !rows.is_empty() {
            body = body.child(self.pick(&at, label, &rows, now));
        }
        let to = at.clone();
        body.child(pickers::add_row(
            self.k,
            self.s,
            &format!("{}-new", key(&at)),
            "Or name something new",
            move |s, name| rewrite(s, &to, Some(json!(crate::model::slug(&name)))),
        ))
    }

    /// What a number starts at before any choice adds to it.
    fn start_of(&self, id: &str) -> El {
        let book = self.s.open_book_doc();
        let held = book.and_then(|book| book.creation["starts"][id].as_i64());
        if id.is_empty() {
            return paper::support(self.k, "Name it to set what it starts at.");
        }
        let path = format!("starts/{id}");
        let to = path.clone();
        pickers::number_opt(
            self.k,
            self.s,
            &format!("{}-start", key(&path)),
            "Starts at",
            held,
            -9999..=9999,
            true,
            move |s, value| write(s, &to, value.map(|value| json!(value))),
        )
    }

    /// What an option gives, in a line.
    fn gives(&self, rows: &[Value]) -> String {
        let one = |gift: &Value| {
            let name = self.known.label(word(gift, "key"));
            match (gift["add"].as_str(), gift["by"].is_null()) {
                (Some(text), _) => format!("{text} in {name}"),
                (_, false) => format!("{name} +{}", self.known.say(&gift["by"])),
                _ => format!("{name} is {}", self.known.say(&gift["set"])),
            }
        };
        rows.iter().map(one).collect::<Vec<_>>().join(", ")
    }

    fn options(&mut self, path: &str, rows: &[Value]) -> El {
        let mut body = col()
            .w_full()
            .gap(8.0)
            .child(paper::label(self.k, "Options"));
        for (at, option) in rows.iter().enumerate() {
            let path = format!("{path}/{at}");
            let id = option.as_str().unwrap_or_else(|| word(option, "id"));
            let gives = self.gives(list(option, "gives"));
            let about = if gives.is_empty() {
                word(option, "help")
            } else {
                &gives
            };
            let line = [id, about];
            let line = line.into_iter().filter(|text| !text.is_empty());
            let line = line.collect::<Vec<_>>().join(" · ");
            body = body.child(fold(self.s, self.k, &path, &line));
            if !unfolded(self.s, &path) {
                continue;
            }
            // A bare word becomes a full option once it has something to say.
            let full = if option.is_string() {
                json!({"id": id})
            } else {
                option.clone()
            };
            let mut inner = inset();
            if option.is_string() {
                let to = path.clone();
                inner = inner.child(press(
                    self.k,
                    "Say what this gives",
                    format!("{}-full", key(&path)),
                    move |s| rewrite(s, &to, Some(full.clone())),
                ));
            } else {
                inner = inner
                    .child(self.words(&format!("{path}/id"), "Name", &full))
                    .child(self.words(&format!("{path}/help"), "What the player reads", &full))
                    .child(self.gifts(&format!("{path}/gives"), list(&full, "gives")))
                    .child(self.maybe(
                        &format!("{path}/needs"),
                        "Only when",
                        &full["needs"],
                        blank("has", self.known),
                    ));
                if !full["needs"].is_null() {
                    inner = inner.child(self.words(
                        &format!("{path}/says"),
                        "What the player reads when it is refused",
                        &full,
                    ));
                }
            }
            body = body.child(inner.child(remove(self.k, &path, "this option")));
        }
        let to = format!("{path}/{}", rows.len());
        body.child(pickers::add_row(
            self.k,
            self.s,
            &format!("{}-new", key(path)),
            "Name an option",
            move |s, name| rewrite(s, &to, Some(json!({"id": name}))),
        ))
    }

    fn part(&mut self, path: &str, part: &Value) -> El {
        let kind = word(part, "kind");
        let mut body = col().w_full().gap(12.0);
        if kind != "rules" {
            body = body
                .child(self.words(&format!("{path}/title"), "Title", part))
                .child(self.words(&format!("{path}/help"), "What the player reads", part));
        }
        if matches!(kind, "ratings" | "picks" | "list") {
            body = body.child(self.kept(&format!("{path}/key"), part));
        }
        match kind {
            "fields" => {
                for (at, field) in list(part, "fields").iter().enumerate() {
                    let path = format!("{path}/fields/{at}");
                    body = body.child(self.question(&path, field));
                }
                let to = format!("{path}/fields/{}", list(part, "fields").len());
                body = body.child(pickers::add_row(
                    self.k,
                    self.s,
                    &format!("{}-new", key(path)),
                    "Ask for something",
                    move |s, name| {
                        rewrite(
                            s,
                            &to,
                            Some(json!({"key": crate::model::slug(&name), "label": name, "type": "text"})),
                        );
                    },
                ));
            }
            "ratings" => {
                for (at, item) in list(part, "items").iter().enumerate() {
                    let path = format!("{path}/items/{at}");
                    body = body.child(
                        inset()
                            .child(self.words(&format!("{path}/name"), "Rating", item))
                            .child(self.formula(&format!("{path}/min"), "Lowest", &item["min"]))
                            .child(self.formula(&format!("{path}/max"), "Highest", &item["max"]))
                            .child(remove(self.k, &path, "this rating")),
                    );
                }
                let to = format!("{path}/items/{}", list(part, "items").len());
                body = body.child(pickers::add_row(
                    self.k,
                    self.s,
                    &format!("{}-new", key(path)),
                    "Name a rating",
                    move |s, name| {
                        rewrite(
                            s,
                            &to,
                            Some(json!({"name": name, "min": {"lit": 0}, "max": {"lit": 3}})),
                        );
                    },
                ));
                body = body
                    .child(self.budget(&format!("{path}/budget"), &part["budget"]))
                    .child(self.dice(
                        &format!("{path}/dice"),
                        "Players roll for these",
                        &part["dice"],
                    ));
                if part["dice"].is_object() {
                    let others: Vec<(String, String)> =
                        std::iter::once((String::new(), "Nothing else".into()))
                            .chain(
                                self.known
                                    .rated
                                    .iter()
                                    .filter(|(id, _)| id != word(part, "key"))
                                    .cloned(),
                            )
                            .collect();
                    body = body
                        .child(self.words(
                            &format!("{path}/roll_label"),
                            "Words on the button",
                            part,
                        ))
                        .child(switch(
                            self.k,
                            &format!("{path}/locked"),
                            "Only the dice may change them",
                            part["locked"] == true,
                            Value::Null,
                            json!(true),
                        ))
                        .child(self.pick(
                            &format!("{path}/copies"),
                            "The roll also fills in",
                            &others,
                            word(part, "copies"),
                        ));
                }
            }
            "picks" => {
                body = body
                    .child(self.formula(&format!("{path}/min"), "At least", &part["min"]))
                    .child(self.formula(&format!("{path}/max"), "At most", &part["max"]))
                    .child(switch(
                        self.k,
                        &format!("{path}/own"),
                        "Players may write their own",
                        part["own"] == true,
                        Value::Null,
                        json!(true),
                    ))
                    .child(self.options(&format!("{path}/options"), list(part, "options")));
            }
            "list" => {
                body = body
                    .child(self.formula(&format!("{path}/min"), "At least", &part["min"]))
                    .child(self.formula(&format!("{path}/max"), "At most", &part["max"]));
            }
            "derived" => {
                for (at, item) in list(part, "items").iter().enumerate() {
                    let path = format!("{path}/items/{at}");
                    let start = json!({"lit": 0});
                    body = body.child(
                        inset()
                            .child(self.words(&format!("{path}/label"), "Name", item))
                            .child(self.kept(&format!("{path}/key"), item))
                            .child(self.maybe(
                                &format!("{path}/value"),
                                "Work it out",
                                &item["value"],
                                start,
                            ))
                            .child(switch(
                                self.k,
                                &format!("{path}/hidden"),
                                "Keep it off the form",
                                item["hidden"] == true,
                                Value::Null,
                                json!(true),
                            ))
                            .child(remove(self.k, &path, "this number")),
                    );
                }
                let to = format!("{path}/items/{}", list(part, "items").len());
                body = body.child(pickers::add_row(
                    self.k,
                    self.s,
                    &format!("{}-new", key(path)),
                    "Name a number",
                    move |s, name| {
                        rewrite(
                            s,
                            &to,
                            Some(json!({"key": crate::model::slug(&name), "label": name,
                                        "value": {"lit": 0}})),
                        );
                    },
                ));
            }
            _ => {
                for (at, rule) in list(part, "rules").iter().enumerate() {
                    let path = format!("{path}/rules/{at}");
                    body = body.child(
                        inset()
                            .child(self.words(
                                &format!("{path}/says"),
                                "What the player reads until this is true",
                                rule,
                            ))
                            .child(self.formula(
                                &format!("{path}/must"),
                                "Must be true",
                                &rule["must"],
                            ))
                            .child(remove(self.k, &path, "this rule")),
                    );
                }
                let to = format!("{path}/rules/{}", list(part, "rules").len());
                let start = blank("not", self.known);
                body = body.child(press(
                    self.k,
                    "Add a rule",
                    format!("{}-new", key(path)),
                    move |s| rewrite(s, &to, Some(json!({"says": "", "must": start}))),
                ));
            }
        }
        body.child(self.maybe(
            &format!("{path}/when"),
            "Show this only when",
            &part["when"],
            blank("has", self.known),
        ))
        .child(remove(self.k, path, "this part"))
    }

    fn question(&mut self, path: &str, field: &Value) -> El {
        let shape = word(field, "type");
        let mut body = inset()
            .child(self.words(&format!("{path}/label"), "Question", field))
            .child(self.kept(&format!("{path}/key"), field))
            .child(self.pick(&format!("{path}/type"), "Answer", &own(ANSWERS), shape));
        let must = if shape == "choice" {
            field["required"] != false
        } else {
            field["required"] == true
        };
        body = body.child(switch(
            self.k,
            &format!("{path}/required"),
            "Must be answered",
            must,
            if shape == "choice" {
                json!(false)
            } else {
                Value::Null
            },
            if shape == "choice" {
                Value::Null
            } else {
                json!(true)
            },
        ));
        match shape {
            "choice" => {
                body = body.child(self.options(&format!("{path}/options"), list(field, "options")));
            }
            "number" => {
                let start = json!({"lit": 0});
                body = body
                    .child(self.maybe(
                        &format!("{path}/min"),
                        "Lowest",
                        &field["min"],
                        start.clone(),
                    ))
                    .child(self.maybe(&format!("{path}/max"), "Highest", &field["max"], start))
                    .child(self.dice(
                        &format!("{path}/dice"),
                        "Players roll for it",
                        &field["dice"],
                    ));
            }
            _ => {}
        }
        body.child(self.maybe(
            &format!("{path}/when"),
            "Ask only when",
            &field["when"],
            blank("has", self.known),
        ))
        .child(remove(self.k, path, "this question"))
    }

    fn budget(&mut self, path: &str, budget: &Value) -> El {
        let on = budget.is_object();
        let mut body = col().w_full().gap(8.0).child(switch(
            self.k,
            path,
            "Players have points to spend",
            on,
            Value::Null,
            json!({"label": "Points", "total": {"lit": 10}}),
        ));
        if !on {
            return body;
        }
        body = body
            .child(self.words(&format!("{path}/label"), "Called", budget))
            .child(self.formula(&format!("{path}/total"), "Points", &budget["total"]))
            .child(switch(
                self.k,
                &format!("{path}/spare"),
                "Points may be left over",
                budget["spare"] == true,
                Value::Null,
                json!(true),
            ))
            .child(switch(
                self.k,
                &format!("{path}/prices"),
                "Set a price for each value",
                budget["prices"].is_object(),
                Value::Null,
                json!({"0": 0, "1": 1, "2": 2, "3": 3}),
            ));
        let Some(prices) = budget["prices"].as_object() else {
            return body.child(self.maybe(
                &format!("{path}/from"),
                "Some of each rating is free",
                &budget["from"],
                json!({"lit": 0}),
            ));
        };
        let mut rows: Vec<(i64, i64)> = prices
            .iter()
            .filter_map(|(at, cost)| Some((at.parse().ok()?, cost.as_i64()?)))
            .collect();
        rows.sort();
        let mut line = row().w_full().gap(8.0).flex_wrap();
        for (value, cost) in &rows {
            let to = format!("{path}/prices/{value}");
            let id = key(&to);
            line = line.child(pickers::number_opt(
                self.k,
                self.s,
                &id,
                &format!("Price of {value}"),
                Some(*cost),
                -999..=9999,
                true,
                move |s, cost| write(s, &to, cost.map(|cost| json!(cost))),
            ));
        }
        let next = rows.last().map_or(0, |(value, _)| value + 1);
        let (to, cost) = (
            format!("{path}/prices/{next}"),
            rows.last().map_or(0, |(_, cost)| *cost),
        );
        body.child(line).child(press(
            self.k,
            &format!("Add a price for {next}"),
            format!("{}-price", key(path)),
            move |s| rewrite(s, &to, Some(json!(cost))),
        ))
    }
}

/// What an author typed, as the value it names.
fn plain(text: &str) -> Value {
    let text = text.trim();
    match text.to_lowercase().as_str() {
        "yes" => json!(true),
        "no" => json!(false),
        _ => text
            .parse::<i64>()
            .map_or_else(|_| json!(text), |n| json!(n)),
    }
}

fn title(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

fn start_form(s: &mut Studio) {
    rewrite(
        s,
        "",
        Some(
            json!({"version": creation_plan::VERSION, "title": "Character", "starts": {},
            "sections": [{"id": "identity", "title": "Character", "kind": "fields", "fields": [
                {"key": "name", "label": "Name", "type": "text", "required": true}]}]}),
        ),
    );
}

/// The page that says how a character is made.
pub fn screen(s: &Studio, k: &Kit, layer: &mut Vec<El>, book: &Book) -> El {
    let plan = &book.creation;
    let page = col().key("making").w_full().min_w(0.0).gap(12.0);
    let page = page.child(paper::label(k, "Making a character"));
    if !plan["sections"].is_array() {
        return page
            .child(paper::support(
                k,
                "Write the form players fill in: what they choose, what they spend, and the numbers that follow.",
            ))
            .child(press(k, "Write a character form", "making-start".into(), start_form));
    }
    let known = known(plan);
    let mut ui = Page {
        s,
        k,
        layer,
        known: &known,
    };
    let mut page = page.child(ui.words("title", "Title", plan)).child(ui.words(
        "summary",
        "What the player reads first",
        plan,
    ));
    let faults = creation_plan::faults(plan);
    if !faults.is_empty() {
        let mut wrong = col().key("making-faults").w_full().gap(4.0);
        for fault in &faults {
            let line = format!("{}: {}.", place(plan, &fault.path), fault.message);
            wrong = wrong.child(paper::support(k, &line));
        }
        page = page.child(paper::label(k, "To repair")).child(wrong);
    }
    let open = s.drafts.get("@making-part").map(|edit| edit.text.clone());
    for (at, part) in list(plan, "sections").iter().enumerate() {
        let path = format!("sections/{at}");
        let on = open.as_deref() == Some(path.as_str());
        let name = match word(part, "title") {
            "" => KINDS
                .iter()
                .find(|(id, _)| *id == word(part, "kind"))
                .map_or("Part", |(_, label)| *label),
            title => title,
        };
        let to = path.clone();
        let head = Button::new(name)
            .variant(if on {
                ButtonVariant::Submit
            } else {
                ButtonVariant::Outline
            })
            .on_press(move |s: &mut Studio| {
                s.draft_mut("@making-part").text = if on { String::new() } else { to.clone() };
            })
            .build(k)
            .key(format!("{}-open", key(&path)))
            .press_on_return();
        page = page.child(head);
        if on {
            page = page.child(ui.part(&path, part));
        }
    }
    let count = list(plan, "sections").len();
    let mut add = row().w_full().gap(8.0).flex_wrap();
    for (kind, label) in KINDS {
        let start = json!({"id": format!("{kind}-{count}"), "kind": kind,
                           "title": if *kind == "rules" { "" } else { *label }});
        let start = match *kind {
            "picks" | "list" => {
                let mut start = start;
                start["key"] = json!(format!("{kind}-{count}"));
                start["min"] = json!({"lit": 0});
                start["max"] = json!({"lit": 3});
                start
            }
            "ratings" => {
                let mut start = start;
                start["key"] = json!(format!("{kind}-{count}"));
                start
            }
            _ => start,
        };
        add = add.child(press(k, label, format!("making-add-{kind}"), move |s| {
            let path = format!("sections/{count}");
            rewrite(s, &path, Some(start.clone()));
            s.draft_mut("@making-part").text = path;
        }));
    }
    page.child(paper::label(k, "Add a part")).child(add)
}

/// A fault's place in the author's own words.
fn place(plan: &Value, path: &str) -> String {
    let mut steps = path.split('.').skip(1);
    if steps.next() != Some("sections") {
        return "The form".into();
    }
    let part = steps
        .next()
        .and_then(|at| at.parse::<usize>().ok())
        .and_then(|at| list(plan, "sections").get(at));
    let Some(part) = part else {
        return "The form".into();
    };
    let name = match word(part, "title") {
        "" => "A part",
        title => title,
    };
    let inner = steps
        .next()
        .zip(steps.next().and_then(|at| at.parse::<usize>().ok()))
        .and_then(|(list_key, at)| list(part, list_key).get(at))
        .map(|row| {
            let words = ["label", "name", "id", "says"].map(|key| word(row, key));
            let found = words.into_iter().find(|text| !text.is_empty());
            found.or(row.as_str()).unwrap_or_default().to_string()
        })
        .filter(|text| !text.is_empty());
    inner.map_or_else(|| name.into(), |inner| format!("{name}, {inner}"))
}
