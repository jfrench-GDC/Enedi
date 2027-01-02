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
    ("table", "A table, such as weapons"),
    ("dice", "Dice the players make themselves"),
    ("derived", "Numbers worked out"),
    ("points", "A pot of points"),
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
    ("signed", "A bonus with its sign"),
    ("commas", "A large number with commas"),
    ("card", "A card with named parts"),
    ("costs", "What a list costs in all"),
    ("rank", "The largest, second largest and so on"),
];
/// What a list is asked for.
const HOLDS: &[(&str, &str)] = &[
    ("name", "One thing"),
    ("every", "Everything on another list"),
    ("some", "Anything on another list"),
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
/// What a rating always says of itself. Anything else is the author's detail.
const RATING: [&str; 9] = [
    "name", "min", "max", "start", "step", "dice", "named", "unpicked", "hidden",
];
/// Where the answers to a choice come from.
const FROM: &[(&str, &str)] = &[
    ("", "What you write here"),
    ("party", "The other characters"),
    ("factions", "The factions"),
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
    typed_as(s, k, path, path, label, value, |text| {
        (!text.trim().is_empty()).then(|| json!(text))
    })
}

/// A box of words. What is typed is read by `into` and written at `at`.
fn typed_as(
    s: &Studio,
    k: &Kit,
    path: &str,
    at: &str,
    label: &str,
    value: &str,
    into: impl Fn(String) -> Option<Value> + 'static,
) -> El {
    let draft = format!("@making:{}:{path}", s.book.as_deref().unwrap_or(""));
    let start = TextEdit::new(value);
    let edit = s.drafts.get(&draft).unwrap_or(&start);
    let (edit_key, read_key, first, at) = (draft.clone(), draft, value.to_string(), at.to_string());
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
                    write(s, &at, into(text.unwrap_or_default()));
                })
                .build(k)
                .key(key(path)),
        )
        .build(k)
}

/// The head of one part of the form: its name, its kind, and a mark that says whether
/// it is open.
fn section_head(
    k: &Kit,
    name: &str,
    kind: &str,
    open: bool,
    key: String,
    on_press: impl Fn(&mut Studio) + 'static,
) -> El {
    use crate::parts::{Type, line, quiet_words, words};
    let face = row()
        .w_full()
        .min_h(44.0)
        .px(4.0)
        .gap(10.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], line(k))
        .child(words(k, Type::Body, if open { "▾" } else { "▸" }));
    // The kind sits under the name, so neither takes the other's room: a long name
    // wraps and a long kind is cut short.
    let mut names = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .py(6.0)
        .child(words(k, Type::Heading, name));
    if !kind.is_empty() {
        names = names.child(quiet_words(k, Type::Label, kind).truncate());
    }
    let face = face.child(names);
    let spoken = if kind.is_empty() {
        name.to_owned()
    } else {
        format!("{name}, {kind}")
    };
    face.role("button")
        .label(spoken)
        .expanded(open)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 2.0, shell::brass())
        .on_press(on_press)
        .key(key)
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
    let (mut each, mut rated, mut asks) = (Vec::new(), false, Vec::new());
    for part in list(plan, "sections") {
        let (at, title) = (word(part, "key"), word(part, "title"));
        for field in list(part, "fields") {
            keep(&mut out.values, word(field, "key"), word(field, "label"));
        }
        for tally in list(part, "tallies") {
            keep(&mut out.values, word(tally, "key"), "");
        }
        if !part["must"].is_null() || !list(part, "tallies").is_empty() {
            asks.push(word(part, "kind") == "ratings");
        }
        match word(part, "kind") {
            "ratings" => {
                keep(&mut out.rated, at, title);
                each.extend(list(part, "items").iter().filter_map(Value::as_object));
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
                    each.extend(list(item, "each").iter().filter_map(Value::as_object));
                }
            }
            _ => {}
        }
        if word(part, "kind") == "ratings" {
            keep(&mut out.values, at, title);
            rated = true;
        }
    }
    for (id, held) in plan["starts"].as_object().into_iter().flatten() {
        let kind = if held.is_array() {
            &mut out.lists
        } else {
            &mut out.values
        };
        keep(kind, id, "");
    }
    if rated || !each.is_empty() {
        keep(&mut out.values, "each.name", "The one being worked out");
    }
    let of_ratings = [
        ("value", "The value chosen"),
        ("start", "What it starts at"),
    ];
    let of_lines = [
        ("cost", "What the line says it costs"),
        ("kind", "The words before its colon"),
        ("text", "The whole line"),
    ];
    for (on, rows) in [(true, &of_ratings[..]), (false, &of_lines[..])] {
        if asks.contains(&on) {
            for (id, label) in rows {
                keep(&mut out.values, &format!("each.{id}"), label);
            }
        }
    }
    if !asks.is_empty() {
        keep(&mut out.values, "each.name", "The one being worked out");
    }
    let plain = |detail: &&String| !RATING.contains(&detail.as_str());
    for detail in each.into_iter().flat_map(Map::keys).filter(plain) {
        let label = format!("Its own detail: {detail}");
        keep(&mut out.values, &format!("each.{detail}"), &label);
    }
    out
}

/// What a formula may read, in the order the page lists it.
#[cfg(test)]
pub fn readable(plan: &Value) -> Vec<String> {
    known(plan).values.into_iter().map(|(id, _)| id).collect()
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
            "ref" if node["by"].is_null() => match word(node, "ref").strip_prefix("each.") {
                Some("name") => "its name".into(),
                Some(detail) => format!("its “{detail}”"),
                None => held("ref"),
            },
            "ref" => format!("{} for {}", held("ref"), self.say(&node["by"])),
            "has" => {
                let what = match (&node["every"], &node["some"]) {
                    (Value::String(_), _) => format!("all of {}", held("every")),
                    (_, Value::String(_)) => format!("any of {}", held("some")),
                    _ => self.say(&node["name"]),
                };
                format!("{} has {what}", held("has"))
            }
            "signed" => format!("{} with its sign", self.say(&node["signed"])),
            "commas" => format!("{} with commas", self.say(&node["commas"])),
            "card" => {
                let one = |row: &Value| format!("{} {}", word(row, "key"), self.say(&row["use"]));
                let parts: Vec<String> = list(node, "card").iter().map(one).collect();
                parts.join(", ")
            }
            "count" => format!("how many {}", held("count")),
            "costs" => format!("what {} cost", held("costs")),
            "rank" => {
                let of = match node["among"].as_str() {
                    Some(key) => self.label(key),
                    None => each("of").join(", "),
                };
                let place = self.say(&node["rank"]);
                format!("number {place} from the top of {of}")
            }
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
        "costs" => json!({"costs": first(&known.lists)}),
        "rank" => json!({"rank": {"lit": 1}, "among": first(&known.rated)}),
        "if" => json!({"if": {"calc": "gte", "of": [{"lit": 1}, {"lit": 1}]},
                       "then": {"lit": 1}, "else": {"lit": 0}}),
        "all" | "any" => json!({kind: [{"calc": "gte", "of": [{"lit": 1}, {"lit": 1}]}]}),
        "not" => json!({"not": {"calc": "eq", "of": [{"lit": 1}, {"lit": 1}]}}),
        "die" => json!({"die": {"lit": "1d6"}, "plus": {"lit": 0}}),
        "look" => json!({"look": {"ref": first(&known.values)},
                         "rows": [{"at": 1, "use": {"lit": 0}}], "else": {"lit": 0}}),
        "text" => json!({"text": [{"lit": "Words"}]}),
        "lines" => json!({"lines": [{"lit": "A line"}]}),
        "signed" => json!({"signed": {"ref": first(&known.values)}}),
        "commas" => json!({"commas": {"ref": first(&known.values)}}),
        "card" => json!({"card": [{"key": "name", "use": {"lit": "Its name"}}]}),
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
            if line.chars().count() > 72 {
                line = line.chars().take(71).chain(['…']).collect();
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
                body = body
                    .child(self.pick(&under("ref"), "What to read", &rows, word(node, "ref")))
                    .child(self.maybe(
                        &under("by"),
                        "Read only the one named",
                        &node["by"],
                        json!({"ref": "each.name"}),
                    ));
            }
            "has" => {
                let rows = self.known.lists.clone();
                body = body
                    .child(self.pick(&under("has"), "List", &rows, word(node, "has")))
                    .child(self.holds(path, node))
                    .child(switch(
                        self.k,
                        &under("detail"),
                        "Leave out what a line says in brackets",
                        node["detail"] == true,
                        Value::Null,
                        json!(true),
                    ));
            }
            "count" => {
                let rows = self.known.lists.clone();
                body = body.child(self.pick(&under("count"), "List", &rows, word(node, "count")));
            }
            "costs" => {
                let rows = self.known.lists.clone();
                body = body
                    .child(self.pick(&under("costs"), "List", &rows, word(node, "costs")))
                    .child(paper::support(
                        self.k,
                        "Each line ends with its cost in brackets, such as Status (3).",
                    ));
            }
            "rank" => {
                let several = node["of"].is_array();
                body = body
                    .child(self.formula(&under("rank"), "Which, 1 for the largest", &node["rank"]))
                    .child(self.among(path, several));
                if several {
                    body = body.child(self.several(&under("of"), list(node, "of"), "value"));
                } else {
                    let rows = self.known.rated.clone();
                    let now = word(node, "among");
                    body = body.child(self.pick(&under("among"), "Ratings", &rows, now));
                }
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
                if kind == "lines" {
                    body = body
                        .child(self.words(&under("before"), "Start each line with", node))
                        .child(switch(
                            self.k,
                            &under("sort"),
                            "Put them in order, each once",
                            node["sort"] == true,
                            Value::Null,
                            json!(true),
                        ));
                }
            }
            "signed" => {
                body = body.child(self.formula(&under("signed"), "Bonus", &node["signed"]));
            }
            "commas" => {
                body = body.child(self.formula(&under("commas"), "Number", &node["commas"]));
            }
            "card" => {
                for (at, part) in list(node, "card").iter().enumerate() {
                    let path = format!("{path}/card/{at}");
                    body = body
                        .child(self.words(&format!("{path}/key"), "Part", part))
                        .child(self.formula(&format!("{path}/use"), "Says", &part["use"]))
                        .child(remove(self.k, &path, "this part of the card"));
                }
                let to = format!("{path}/card/{}", list(node, "card").len());
                body = body.child(pickers::add_row(
                    self.k,
                    self.s,
                    &format!("{}-new", key(path)),
                    "Name a part of the card",
                    move |s, name| {
                        let part = crate::model::slug(&name);
                        rewrite(s, &to, Some(json!({"key": part, "use": {"lit": ""}})))
                    },
                ));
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

    /// Whether numbers are ranked from a part's ratings or from a list of sums.
    fn among(&self, path: &str, several: bool) -> El {
        let first = self.known.rated.first().map_or("", |row| &row.0);
        let next = if several {
            json!({"rank": {"lit": 1}, "among": first})
        } else {
            json!({"rank": {"lit": 1}, "of": [{"lit": 1}, {"lit": 1}]})
        };
        let to = path.to_string();
        let label = "Rank several sums instead of one part's ratings";
        pickers::switch(
            self.k,
            label,
            &format!("{}-of-on", key(path)),
            several,
            move |s| {
                rewrite(s, &to, Some(next.clone()));
            },
        )
    }

    /// What a list must have: one thing, or the lines of another list.
    fn holds(&mut self, path: &str, node: &Value) -> El {
        let how = ["every", "some"]
            .into_iter()
            .find(|id| node[*id].is_string());
        let how = how.unwrap_or("name");
        let (to, held) = (path.to_string(), node.clone());
        let other = self.known.lists.first().map(|row| row.0.clone());
        let chooser = pickers::select(
            self.k,
            self.layer,
            self.s,
            &format!("{}-what", key(path)),
            "Has",
            &own(HOLDS),
            how,
            move |s, id| {
                let mut next = held.clone();
                if let Some(next) = next.as_object_mut() {
                    next.retain(|key, _| !HOLDS.iter().any(|(id, _)| id == key));
                    let empty = json!(if id == "name" {
                        ""
                    } else {
                        other.as_deref().unwrap_or("")
                    });
                    next.insert(id.to_string(), empty);
                }
                rewrite(s, &to, Some(next));
            },
        );
        let at = format!("{path}/{how}");
        let body = col().w_full().gap(8.0).child(chooser);
        if how == "name" {
            return body.child(self.formula(&at, "Which", &node["name"]));
        }
        let rows = self.known.lists.clone();
        body.child(self.pick(&at, "The other list", &rows, word(node, how)))
    }

    /// One rule that works out a number for each of several names.
    fn each(&mut self, path: &str, item: &Value) -> El {
        let at = format!("{path}/each");
        let on = item["each"].is_array();
        let mut body = col().w_full().gap(8.0).child(switch(
            self.k,
            &at,
            "Work out one for each of several names",
            on,
            Value::Null,
            json!([{"name": "First"}]),
        ));
        if !on {
            return body;
        }
        let rows = list(item, "each");
        let mut details: Vec<&str> = Vec::new();
        for detail in rows.iter().filter_map(Value::as_object).flat_map(Map::keys) {
            if detail != "name" && !details.contains(&detail.as_str()) {
                details.push(detail);
            }
        }
        for (n, each) in rows.iter().enumerate() {
            let path = format!("{at}/{n}");
            let mut line = self.known.say(&each["name"]);
            for detail in &details {
                if !each[*detail].is_null() {
                    line.push_str(&format!(" · {detail} {}", shown(&each[*detail])));
                }
            }
            body = body.child(fold(self.s, self.k, &path, &line));
            if !unfolded(self.s, &path) {
                continue;
            }
            let mut inner =
                inset().child(self.formula(&format!("{path}/name"), "Name", &each["name"]));
            for detail in &details {
                inner =
                    inner.child(self.literal(&format!("{path}/{detail}"), &title(detail), each));
            }
            body = body.child(inner.child(remove(self.k, &path, "this name")));
        }
        let (to, first) = (format!("{at}/{}", rows.len()), format!("{at}/0"));
        body = body
            .child(pickers::add_row(
                self.k,
                self.s,
                &format!("{}-new", key(&at)),
                "Add a name",
                move |s, name| rewrite(s, &to, Some(json!({"name": name}))),
            ))
            .child(pickers::add_row(
                self.k,
                self.s,
                &format!("{}-detail", key(&at)),
                "Give every name a detail, such as the ability it uses",
                move |s, name| {
                    let to = format!("{first}/{}", crate::model::slug(&name));
                    unfold(s, &first, true);
                    rewrite(s, &to, Some(json!("")));
                },
            ));
        body.child(self.maybe(
            &format!("{path}/only"),
            "Leave some out: work it out only when",
            &item["only"],
            blank("has", self.known),
        ))
    }

    /// What one row of a table answers to: a number or a word.
    fn literal(&self, path: &str, label: &str, held: &Value) -> El {
        let name = path.rsplit('/').next().unwrap_or(path);
        typed_as(
            self.s,
            self.k,
            path,
            path,
            label,
            &shown(&held[name]),
            |text| Some(plain(&text)),
        )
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
            for (part, label, start) in [
                ("times", "Multiply the total", 5),
                ("tries", "Roll more than once and keep the best", 2),
            ] {
                let at = format!("{path}/{part}");
                body = body.child(self.maybe(&at, label, &dice[part], json!({"lit": start})));
            }
        }
        body
    }

    /// What must be true of each rating or line, and what the player reads.
    fn must(&mut self, path: &str, part: &Value) -> El {
        let (start, at) = (blank("not", self.known), format!("{path}/must"));
        let label = "Something must be true of each one";
        let mut body = self.maybe(&at, label, &part["must"], start);
        if !part["must"].is_null() {
            let says = "What the player reads after its name";
            body = body.child(self.words(&format!("{path}/says"), says, part));
        }
        body
    }

    /// Totals kept while the ratings are read, for a sum or a pot of points.
    fn tallies(&mut self, path: &str, rows: &[Value]) -> El {
        let mut body = col().w_full().gap(8.0);
        for (at, tally) in rows.iter().enumerate() {
            let path = format!("{path}/{at}");
            let name = self.known.label(word(tally, "key"));
            let mut inner = inset().child(paper::label(self.k, &format!("Running total: {name}")));
            inner = inner
                .child(self.maybe(
                    &format!("{path}/only"),
                    "Count only the ones where",
                    &tally["only"],
                    blank("has", self.known),
                ))
                .child(self.maybe(
                    &format!("{path}/add"),
                    "Add this for each, instead of one",
                    &tally["add"],
                    json!({"ref": "each.value"}),
                ));
            body = body.child(inner.child(remove(self.k, &path, "this running total")));
        }
        let to = format!("{path}/{}", rows.len());
        body.child(pickers::add_row(
            self.k,
            self.s,
            &format!("{}-new", key(path)),
            "Name a running total, such as points spent",
            move |s, name| {
                let at = format!("work.{}", crate::model::slug(&name));
                rewrite(s, &to, Some(json!({"key": at})));
            },
        ))
    }

    /// Named parts side by side, and the rows every character has.
    fn table(&mut self, path: &str, part: &Value) -> El {
        let columns = list(part, "columns");
        let mut body = col().w_full().gap(8.0);
        for (at, column) in columns.iter().enumerate() {
            let path = format!("{path}/columns/{at}");
            body = body
                .child(self.words(&format!("{path}/label"), "Column", column))
                .child(remove(self.k, &path, "this column"));
        }
        let to = format!("{path}/columns/{}", columns.len());
        body = body.child(pickers::add_row(
            self.k,
            self.s,
            &format!("{}-column", key(path)),
            "Name a column",
            move |s, name| {
                let column = json!({"key": crate::model::slug(&name), "label": name});
                rewrite(s, &to, Some(column));
            },
        ));
        let always = list(part, "always");
        for (at, held) in always.iter().enumerate() {
            let path = format!("{path}/always/{at}");
            let mut inner = inset().child(paper::label(self.k, "A row everyone has"));
            for (n, cell) in list(held, "card").iter().enumerate() {
                let label = columns
                    .iter()
                    .find(|column| column["key"] == cell["key"])
                    .map_or(word(cell, "key"), |column| word(column, "label"));
                let at = format!("{path}/card/{n}/use");
                inner = inner.child(self.formula(&at, label, &cell["use"]));
            }
            body = body.child(inner.child(remove(self.k, &path, "this row")));
        }
        let to = format!("{path}/always/{}", always.len());
        let cells: Vec<Value> = columns
            .iter()
            .map(|column| json!({"key": column["key"], "use": {"lit": ""}}))
            .collect();
        body.child(press(
            self.k,
            "Add a row everyone has",
            format!("{}-always", key(path)),
            move |s| rewrite(s, &to, Some(json!({"card": cells}))),
        ))
    }

    /// A number, a word, or yes and no. What is typed says which.
    fn fixed(&self, path: &str, node: &Value) -> El {
        let held = shown(node.get("lit").unwrap_or(node));
        let (at, label) = (format!("{path}/lit"), "Number, words, yes or no");
        typed_as(self.s, self.k, &at, path, label, &held, |text| {
            Some(json!({"lit": plain(&text)}))
        })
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
                let held = match &gift["add"] {
                    Value::Array(lines) => lines.iter().map(shown).collect::<Vec<_>>().join("; "),
                    one => shown(one),
                };
                let at = format!("{path}/add");
                let label = "Lines to add, with a semicolon between them";
                typed_as(self.s, self.k, &at, &at, label, &held, |text| {
                    let lines: Vec<&str> = text.split(';').map(str::trim).collect();
                    let lines: Vec<&str> =
                        lines.into_iter().filter(|line| !line.is_empty()).collect();
                    Some(match lines[..] {
                        [] => json!(""),
                        [one] => json!(one),
                        _ => json!(lines),
                    })
                })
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
            match (&gift["add"], gift["by"].is_null()) {
                (Value::String(text), _) => format!("{text} in {name}"),
                (Value::Array(lines), _) => format!(
                    "{} in {name}",
                    lines.iter().map(shown).collect::<Vec<_>>().join(", ")
                ),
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
        if !matches!(kind, "rules" | "points") {
            body = body
                .child(self.words(&format!("{path}/title"), "Title", part))
                .child(self.words(&format!("{path}/help"), "What the player reads", part));
        }
        if matches!(kind, "ratings" | "picks" | "list" | "table" | "dice") {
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
                let rolled = list(part, "fields").iter();
                let rolled = rolled.filter(|field| field["dice"].is_object()).count() > 0;
                if rolled || part["once"] == true {
                    body = body.child(self.once(path, part));
                }
            }
            "ratings" => {
                for (at, item) in list(part, "items").iter().enumerate() {
                    let path = format!("{path}/items/{at}");
                    let mut inner =
                        inset().child(self.words(&format!("{path}/name"), "Rating", item));
                    for (limit, label) in [("min", "Lowest"), ("max", "Highest")] {
                        let at = format!("{path}/{limit}");
                        // One limit for the whole part can stand in for each.
                        inner = inner.child(if part[limit].is_null() {
                            self.formula(&at, label, &item[limit])
                        } else {
                            let label = format!("{label}, if not the same as the rest");
                            self.maybe(&at, &label, &item[limit], json!({"lit": 0}))
                        });
                    }
                    inner = inner.child(self.rating(&path, part, item));
                    body = body.child(inner.child(remove(self.k, &path, "this rating")));
                }
                let to = format!("{path}/items/{}", list(part, "items").len());
                let (low, high) = (part["min"].is_null(), part["max"].is_null());
                body = body.child(pickers::add_row(
                    self.k,
                    self.s,
                    &format!("{}-new", key(path)),
                    "Name a rating",
                    move |s, name| {
                        let mut new = json!({"name": name});
                        for (limit, at, own) in [("min", 0, low), ("max", 3, high)] {
                            if own {
                                new[limit] = json!({"lit": at});
                            }
                        }
                        rewrite(s, &to, Some(new));
                    },
                ));
                for (limit, label, at) in [
                    ("min", "The same lowest for all of them", 0),
                    ("max", "The same highest for all of them", 3),
                    ("start", "Start them all at", 0),
                ] {
                    let start = json!({"lit": at});
                    body = body.child(self.maybe(
                        &format!("{path}/{limit}"),
                        label,
                        &part[limit],
                        start,
                    ));
                }
                body = body
                    .child(self.must(path, part))
                    .child(self.other_list(
                        &format!("{path}/also"),
                        "Also rate what is picked in",
                        word(part, "also"),
                    ))
                    .child(self.tallies(&format!("{path}/tallies"), list(part, "tallies")))
                    .child(self.budget(&format!("{path}/budget"), &part["budget"]))
                    .child(self.dice(
                        &format!("{path}/dice"),
                        "Players roll for these",
                        &part["dice"],
                    ));
                if part["dice"].is_object() || part["once"] == true {
                    body = body.child(self.once(path, part));
                }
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
                        .child(self.maybe(
                            &format!("{path}/dice/when"),
                            "They must be rolled only when",
                            &part["dice"]["when"],
                            blank("not", self.known),
                        ))
                        .child(self.marks(&format!("{path}/marks"), &part["marks"]))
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
                    .child(self.sole(path, part))
                    .child(switch(
                        self.k,
                        &format!("{path}/own"),
                        "Players may write their own",
                        part["own"] == true,
                        Value::Null,
                        json!(true),
                    ))
                    .child(switch(
                        self.k,
                        &format!("{path}/detail"),
                        "Players may add a detail in brackets",
                        part["detail"] == true,
                        Value::Null,
                        json!(true),
                    ));
                body = body.child(self.must(path, part)).child(self.other_list(
                    &format!("{path}/slots"),
                    "They must fill the places listed in",
                    word(part, "slots"),
                ));
                if !word(part, "slots").is_empty() {
                    body = body.child(paper::support(
                        self.k,
                        "Each line is one place: a name, Climb or Swim, any, or Language other than Language (Own).",
                    ));
                }
                let other: Vec<(String, String)> =
                    std::iter::once((String::new(), "The options below".into()))
                        .chain(self.known.lists.iter().cloned())
                        .collect();
                let from = word(part, "from");
                body = body.child(self.pick(
                    &format!("{path}/from"),
                    "Players pick from",
                    &other,
                    from,
                ));
                if from.is_empty() {
                    body =
                        body.child(self.options(&format!("{path}/options"), list(part, "options")));
                }
            }
            "list" => {
                body = body
                    .child(self.formula(&format!("{path}/min"), "At least", &part["min"]))
                    .child(self.formula(&format!("{path}/max"), "At most", &part["max"]))
                    .child(self.must(path, part));
            }
            "table" => {
                body = body
                    .child(self.table(path, part))
                    .child(self.formula(&format!("{path}/min"), "At least", &part["min"]))
                    .child(self.formula(&format!("{path}/max"), "At most", &part["max"]));
            }
            "dice" => {
                for (field, label, unset, range) in [
                    ("dice", "How many dice", 1, 1..=20),
                    ("faces", "Faces on each", 6, 2..=100),
                    ("face_max", "Most points on one face", 1, 1..=99),
                    ("budget", "Points to put on faces", 1, 1..=999),
                ] {
                    let at = format!("{path}/{field}");
                    body = body.child(pickers::number(
                        self.k,
                        self.s,
                        &key(&at),
                        label,
                        part[field].as_i64().unwrap_or(unset),
                        range,
                        move |s, n| write(s, &at, Some(json!(n))),
                    ));
                }
                body = body.child(paper::label(self.k, "What a face can show"));
                let marks = list(part, "attributes");
                for (at, mark) in marks.iter().enumerate() {
                    let path = format!("{path}/attributes/{at}");
                    let name = mark.as_str().unwrap_or_default();
                    body = body
                        .child(typed_as(
                            self.s,
                            self.k,
                            &path,
                            &path,
                            "Mark",
                            name,
                            |text| Some(json!(text.trim())),
                        ))
                        .child(remove(self.k, &path, name));
                }
                let to = format!("{path}/attributes/{}", marks.len());
                body = body
                    .child(pickers::add_row(
                        self.k,
                        self.s,
                        &format!("{}-new", key(&format!("{path}/attributes"))),
                        "Name a mark, such as Strong",
                        move |s, name| rewrite(s, &to, Some(json!(name))),
                    ))
                    .child(self.words(
                        &format!("{path}/counts"),
                        "Also keep how many faces show each mark, under this name",
                        part,
                    ))
                    .child(paper::support(
                        self.k,
                        "To roll these dice in play, open Dice in the engine values and let characters bring their own.",
                    ));
            }
            "points" => {
                body = body
                    .child(self.words(&format!("{path}/label"), "Called", part))
                    .child(self.formula(&format!("{path}/total"), "Points", &part["total"]))
                    .child(self.formula(&format!("{path}/used"), "Spent", &part["used"]))
                    .child(switch(
                        self.k,
                        &format!("{path}/spare"),
                        "Points may be left over",
                        part["spare"] == true,
                        Value::Null,
                        json!(true),
                    ))
                    .child(self.party(path, part))
                    .child(self.beside(path, word(part, "beside")));
            }
            "derived" => {
                for (at, item) in list(part, "items").iter().enumerate() {
                    let path = format!("{path}/items/{at}");
                    let start = json!({"lit": 0});
                    body = body.child(
                        inset()
                            .child(self.words(&format!("{path}/label"), "Name", item))
                            .child(self.kept(&format!("{path}/key"), item))
                            .child(self.each(&path, item))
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

    /// One of the sheet's lists, or none.
    fn other_list(&mut self, path: &str, label: &str, now: &str) -> El {
        let rows: Vec<(String, String)> = std::iter::once((String::new(), "Nothing".into()))
            .chain(self.known.lists.iter().cloned())
            .collect();
        self.pick(path, label, &rows, now)
    }

    /// Which part of the form shows how much of a pot is left.
    fn beside(&mut self, path: &str, now: &str) -> El {
        let book = self.s.open_book_doc();
        let parts = book.map_or(&[][..], |book| list(&book.creation, "sections"));
        let mut rows = vec![(String::new(), "Nowhere".to_string())];
        rows.extend(
            parts
                .iter()
                .filter(|part| !matches!(word(part, "kind"), "rules" | "points"))
                .map(|part| {
                    (
                        word(part, "id").to_string(),
                        word(part, "title").to_string(),
                    )
                }),
        );
        self.pick(&format!("{path}/beside"), "Shown beside", &rows, now)
    }

    /// What a roll also writes down, such as that the numbers were rolled.
    fn marks(&mut self, path: &str, marks: &Value) -> El {
        let on = marks.is_object();
        let first = self.known.values.first().map_or("", |row| &row.0);
        let mut body = col().w_full().gap(8.0).child(switch(
            self.k,
            path,
            "Rolling also answers a question",
            on,
            Value::Null,
            json!({"key": first, "set": ""}),
        ));
        if on {
            let rows = self.known.values.clone();
            body = body
                .child(self.pick(
                    &format!("{path}/key"),
                    "Question",
                    &rows,
                    word(marks, "key"),
                ))
                .child(self.literal(&format!("{path}/set"), "Answer", marks));
        }
        body
    }

    /// The parts of one rating that differ from the rest.
    fn rating(&mut self, path: &str, part: &Value, item: &Value) -> El {
        let mut body = col().w_full().gap(8.0);
        body = body.child(self.maybe(
            &format!("{path}/start"),
            "It starts somewhere else",
            &item["start"],
            json!({"lit": 0}),
        ));
        if part["dice"].is_object() {
            let at = format!("{path}/dice");
            body = body.child(self.dice(&at, "It has its own dice", &item["dice"]));
        }
        body = body.child(self.words(&format!("{path}/group"), "Shown under the heading", item));
        let details = list(part, "items")
            .iter()
            .filter_map(Value::as_object)
            .flat_map(Map::keys);
        let mut seen: Vec<&str> = Vec::new();
        for detail in details {
            let known = RATING.contains(&detail.as_str()) || detail == "group";
            if !known && !seen.contains(&detail.as_str()) {
                seen.push(detail);
                body = body.child(self.literal(&format!("{path}/{detail}"), &title(detail), item));
            }
        }
        for (id, label) in [
            (
                "named",
                "Players finish the name, such as Science (Astronomy)",
            ),
            ("unpicked", "It cannot be picked from another list"),
        ] {
            body = body.child(switch(
                self.k,
                &format!("{path}/{id}"),
                label,
                item[id] == true,
                Value::Null,
                json!(true),
            ));
        }
        let to = path.to_string();
        body.child(pickers::add_row(
            self.k,
            self.s,
            &format!("{}-detail", key(path)),
            "Give it a detail a rule can read",
            move |s, name| {
                let to = format!("{to}/{}", crate::model::slug(&name));
                rewrite(s, &to, Some(json!("")));
            },
        ))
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
                let from = word(field, "from");
                body = body.child(self.pick(
                    &format!("{path}/from"),
                    "They choose from",
                    &own(FROM),
                    from,
                ));
                if from.is_empty() {
                    body = body
                        .child(self.options(&format!("{path}/options"), list(field, "options")));
                }
                body = body.child(self.sole(path, field));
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
        body = body.child(self.maybe(
            &format!("{path}/start"),
            "It is already answered",
            &field["start"],
            json!({"lit": 0}),
        ));
        body.child(self.maybe(
            &format!("{path}/when"),
            "Ask only when",
            &field["when"],
            blank("has", self.known),
        ))
        .child(remove(self.k, path, "this question"))
    }

    fn party(&self, path: &str, points: &Value) -> El {
        self.yes(
            &format!("{path}/party"),
            "The whole party shares them",
            &points["party"],
        )
    }

    fn sole(&self, path: &str, held: &Value) -> El {
        self.yes(
            &format!("{path}/sole"),
            "Only one character may have each",
            &held["sole"],
        )
    }

    fn once(&self, path: &str, part: &Value) -> El {
        self.yes(
            &format!("{path}/once"),
            "They roll once, and keep it",
            &part["once"],
        )
    }

    fn yes(&self, path: &str, label: &str, held: &Value) -> El {
        switch(self.k, path, label, *held == true, Value::Null, json!(true))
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
            .child(self.party(path, budget))
            .child(switch(
                self.k,
                &format!("{path}/prices"),
                "Set a price for each value",
                budget["prices"].is_object(),
                Value::Null,
                json!({"0": 0, "1": 1, "2": 2, "3": 3}),
            ));
        body = body.child(self.maybe(
            &format!("{path}/when"),
            "Points are spent only when",
            &budget["when"],
            blank("not", self.known),
        ));
        let Some(prices) = budget["prices"].as_object() else {
            return body
                .child(self.maybe(
                    &format!("{path}/from"),
                    "Some of each rating is free",
                    &budget["from"],
                    json!({"lit": 0}),
                ))
                .child(self.maybe(
                    &format!("{path}/rate"),
                    "Each step costs more than one point",
                    &budget["rate"],
                    json!({"lit": 2}),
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
        let called = match word(part, "title") {
            "" => word(part, "label"),
            title => title,
        };
        let name = match called {
            "" => KINDS
                .iter()
                .find(|(id, _)| *id == word(part, "kind"))
                .map_or("Part", |(_, label)| *label),
            title => title,
        };
        let to = path.clone();
        // A heading that opens, not a button the width of the page.
        let kind = KINDS
            .iter()
            .find(|(id, _)| *id == word(part, "kind"))
            .map_or("", |(_, label)| *label);
        let head = section_head(
            k,
            name,
            if kind == name { "" } else { kind },
            on,
            format!("{}-open", key(&path)),
            move |s: &mut Studio| {
                s.draft_mut("@making-part").text = if on { String::new() } else { to.clone() };
            },
        );
        page = page.child(head);
        if on {
            page = page.child(ui.part(&path, part));
        }
    }
    let count = list(plan, "sections").len();
    // One button opens the kinds as a list, so nine choices do not crowd the page.
    let adding = s.drafts.contains_key("@making-add");
    let mut add = col().w_full().max_w(480.0).key("making-add-list");
    add = add.child(row().child(crate::parts::button(
        k,
        crate::parts::Rank::Normal,
        if adding { "Cancel" } else { "Add a part" },
        "making-add",
        move |s: &mut Studio| {
            if adding {
                s.drafts.remove("@making-add");
            } else {
                s.draft_mut("@making-add").text = "open".into();
            }
        },
    )));
    for (kind, label) in KINDS.iter().filter(|_| adding) {
        let start = json!({"id": format!("{kind}-{count}"), "kind": kind,
                           "title": if matches!(*kind, "rules" | "points") { "" } else { *label }});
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
            "table" => {
                let mut start = start;
                start["key"] = json!(format!("{kind}-{count}"));
                start["columns"] = json!([{"key": "name", "label": "Name"}]);
                start["min"] = json!({"lit": 0});
                start["max"] = json!({"lit": 20});
                start
            }
            "dice" => {
                let mut start = start;
                start["key"] = json!(format!("{kind}-{count}"));
                start["dice"] = json!(2);
                start["faces"] = json!(6);
                start["face_max"] = json!(1);
                start["budget"] = json!(6);
                start["attributes"] = json!(["Strong", "Quick"]);
                start["title"] = json!("Their own dice");
                start
            }
            "points" => {
                let mut start = start;
                start["label"] = json!("Points");
                start["total"] = json!({"lit": 10});
                start["used"] = json!({"lit": 0});
                start
            }
            _ => start,
        };
        add = add.child(crate::parts::list_row(
            k,
            format!("making-add-{kind}"),
            label,
            "",
            "",
            false,
            move |s: &mut Studio| {
                let path = format!("sections/{count}");
                rewrite(s, &path, Some(start.clone()));
                s.draft_mut("@making-part").text = path;
                s.drafts.remove("@making-add");
            },
        ));
    }
    page.child(add)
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
