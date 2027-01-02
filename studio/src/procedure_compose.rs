//! The controls for steps that pick from a collection, and for what reads them.
//!
//! A designer says where to look, which of those count, and what to do with
//! them. Each control appears once the answer before it gives it a meaning, so a
//! plain "choose one of the others" shows a handful of them.
use super::*;
use enedi_core::contests;
use enedi_core::selection::{self, sources};
use fields::{Entry, Input};

const HOW: &[(&str, &str)] = &[
    ("some", "Chooses some of them"),
    ("share", "Shares a number out over them"),
    ("assign", "Gives each one a job"),
];
const NONE: &[(&str, &str)] = &[
    ("refuse", "Refuse the action"),
    ("skip", "Go on with nothing chosen"),
];
const TIES: &[(&str, &str)] = &[
    ("first", "Keep the one found first"),
    ("all", "Keep them all"),
    ("none", "Keep none of them"),
    ("chance", "Let chance decide"),
];
const GONE: &[(&str, &str)] = &[
    ("drop", "Leave it out and go on"),
    ("again", "Ask the same question again"),
    ("stop", "Call the action off and pay back"),
];
const ORDER: &[(&str, &str)] = &[("highest", "Highest first"), ("lowest", "Lowest first")];
const DOES: &[(&str, &str)] = &[
    ("count", "How many"),
    ("sum", "The total"),
    ("highest", "The highest"),
    ("lowest", "The lowest"),
];
const WHO: &[(&str, &str)] = &[
    ("", "The acting player"),
    ("target", "The character this action is aimed at"),
    ("next", "The next player round the table"),
    ("previous", "The player before"),
];

const KEEP: &[(&str, &str)] = &[
    ("all", "Everyone, best first"),
    ("best", "Only the best"),
    ("worst", "Only the worst"),
    ("reached", "Everyone who reaches a number"),
];
const TIED: &[(&str, &str)] = &[
    ("all", "Keep them all"),
    ("first", "The one who sits first"),
    ("none", "Nobody"),
    ("again", "They throw again"),
];
const SCORE: &[(&str, &str)] = &[
    ("sum", "Add the dice up"),
    ("highest", "The highest die"),
    ("lowest", "The lowest die"),
    ("successes", "Count the successes"),
];

/// The fields of these steps, in the order an author thinks of them.
pub(super) fn entries(op: &str) -> &'static [Entry] {
    const fn special(key: &'static str, label: &'static str) -> Entry {
        Entry {
            key,
            label,
            input: Input::Special,
        }
    }
    const FROM: Entry = special("from", "Look through");
    const WHERE: Entry = special("where", "Only those where");
    const WITHOUT: Entry = special("without", "Leave out");
    const NAME: Entry = Entry {
        key: "as",
        label: "Name of what is picked",
        input: Input::Name,
    };
    static GATHER: [Entry; 10] = [
        FROM,
        WHERE,
        WITHOUT,
        special("same", "Only groups that share"),
        special("size", "How many make a group"),
        special("by", "Put them in order by"),
        Entry {
            key: "order",
            label: "Which comes first",
            input: Input::First(ORDER),
        },
        special("take", "How many to keep"),
        Entry {
            key: "ties",
            label: "When the last place is tied",
            input: Input::First(TIES),
        },
        NAME,
    ];
    static SELECT: [Entry; 16] = [
        Entry {
            key: "prompt",
            label: "Question",
            input: Input::Words,
        },
        special("ask", "Who chooses"),
        FROM,
        WHERE,
        WITHOUT,
        Entry {
            key: "how",
            label: "The player",
            input: Input::First(HOW),
        },
        special("slots", "Jobs"),
        special("total", "How much is shared out"),
        special("least", "At least this many"),
        special("most", "At most this many"),
        special("each_least", "Each one gets at least"),
        special("each_most", "Each one gets at most"),
        Entry {
            key: "spare",
            label: "Some of it may be left over",
            input: Input::Flag(false),
        },
        Entry {
            key: "ordered",
            label: "The order they are chosen in counts",
            input: Input::Flag(false),
        },
        Entry {
            key: "none",
            label: "If there is too little to choose from",
            input: Input::First(NONE),
        },
        NAME,
    ];
    static RECHECK: [Entry; 2] = [
        special("of", "Check again"),
        Entry {
            key: "gone",
            label: "If something is gone",
            input: Input::First(GONE),
        },
    ];
    static CONTEST: [Entry; 13] = [
        special("from", "Who throws"),
        WHERE,
        WITHOUT,
        special("count", "Dice each one throws"),
        special("sides", "Die sides"),
        Entry {
            key: "mode",
            label: "Score them by",
            input: Input::First(SCORE),
        },
        special("success_at", "A success is this or more"),
        special("bonus", "Add to each score"),
        Entry {
            key: "lower_wins",
            label: "The lowest score wins",
            input: Input::Flag(false),
        },
        Entry {
            key: "keep",
            label: "Who is kept",
            input: Input::First(KEEP),
        },
        special("against", "The number to reach"),
        Entry {
            key: "ties",
            label: "When that place is tied",
            input: Input::First(TIED),
        },
        NAME,
    ];
    static GRADE: [Entry; 3] = [
        special("value", "The number to grade"),
        special("bands", "Results"),
        Entry {
            key: "as",
            label: "Keep the result as",
            input: Input::Name,
        },
    ];
    match op {
        "gather" => &GATHER,
        "contest" => &CONTEST,
        "grade" => &GRADE,
        "select" => &SELECT,
        "recheck" => &RECHECK,
        _ => &[],
    }
}

/// Whether a field means anything on this step as it stands.
pub(super) fn matters(step: &Value, key: &str) -> bool {
    let how = step["how"].as_str().unwrap_or("some");
    if step["op"] == "contest" {
        return match key {
            "success_at" => step["mode"] == "successes",
            "against" => step["keep"] == "reached",
            "ties" => matches!(through(step, "keep"), "best" | "worst"),
            _ => true,
        };
    }
    match key {
        "size" => !step["same"].is_null(),
        "order" => !step["by"].is_null(),
        "ties" => !step["by"].is_null() && !step["take"].is_null(),
        "slots" => how == "assign",
        "total" | "each_least" | "each_most" | "spare" => how == "share",
        "ordered" => how == "some",
        _ => true,
    }
}

pub(super) fn fresh(op: &str, name: &str) -> Option<Value> {
    Some(match op {
        "gather" => json!({"op":"gather", "as":name, "from":"others"}),
        "select" => {
            json!({"op":"select", "as":name, "prompt":"What do you choose?", "from":"others",
            "how":"some", "least":literal("number",1), "most":literal("number",1)})
        }
        "contest" => {
            json!({"op":"contest", "as":name, "from":"everyone", "count":literal("number",1),
            "sides":literal("number",6), "keep":"best"})
        }
        "grade" => json!({"op":"grade", "as":name, "value":literal("number",0),
            "bands":[band("result-1", 1), {"id":"result-2", "label":"Result 2"}]}),
        "recheck" => json!({"op":"recheck", "of":"", "gone":"drop"}),
        _ => return None,
    })
}

fn band(id: &str, from: i64) -> Value {
    json!({"id": id, "label": pretty(id), "from": literal("number", from)})
}

/// A step that looks at something picked earlier can only follow a pick.
pub(super) fn can_follow(op: &str, known: &Bindings) -> bool {
    op != "recheck" || picked(known).next().is_some()
}

/// Point a new step at the last thing picked.
pub(super) fn follow(step: &mut Value, known: &Bindings) {
    if step["op"] == "recheck" {
        step["of"] = json!(picked(known).last().map(|(name, _)| name));
    }
}

/// What a pick leaves behind: a list to repeat over, and what the list holds. A
/// grade leaves the result it gave.
pub(super) fn bind(step: &Value, known: &mut Bindings) {
    let name = through(step, "as");
    if step["op"] == "grade" {
        if !name.is_empty() {
            let label = step["label"].as_str().map(str::to_owned);
            known.insert(
                contests::ledger(name),
                Binding {
                    label: label.unwrap_or_else(|| pretty(name)),
                    kind: "grade",
                    capture: None,
                },
            );
        }
        return;
    }
    let held = sources(&step["from"]);
    let kind = match step["op"] == "pull" {
        true => Some("card"),
        false => held.first().and_then(|source| kind_of(source, known)),
    };
    let Some(kind) = kind else {
        return;
    };
    if name.is_empty() {
        return;
    }
    let plain = |label: String, kind| Binding {
        label,
        kind,
        capture: None,
    };
    let label = step["label"].as_str();
    let label = label.map_or_else(|| pretty(name), str::to_owned);
    known.insert(name.into(), plain(label.clone(), "collection"));
    known.insert(selection::ledger(name), plain(label, kind));
}

/// What a collection holds: seats, cards or dice.
fn kind_of(source: &str, known: &Bindings) -> Option<&'static str> {
    if selection::PEOPLE.contains(&source) {
        return Some("seat");
    }
    match source.split_once('.')? {
        ("zone" | "under" | "theirs", _) => Some("card"),
        ("asked", _) => Some("seat"),
        ("roll", _) => Some("die"),
        ("regions", _) => Some("region"),
        ("list", name) => known.get(&selection::ledger(name)).map(|row| row.kind),
        _ => None,
    }
}

/// Everything picked so far, by name.
fn picked(known: &Bindings) -> impl Iterator<Item = (&str, &Binding)> {
    known
        .iter()
        .filter_map(|(id, row)| Some((id.strip_prefix("picked.")?, row)))
}

/// The picks that hold dice, for a step that throws some of them again.
pub(super) fn dice_picks(known: &Bindings) -> Vec<(String, String)> {
    let dice = picked(known).filter(|(_, row)| row.kind == "die");
    dice.map(|(id, row)| (id.to_owned(), row.label.clone()))
        .collect()
}

/// A rule about each thing of a collection can read what that thing holds.
/// `of` names the pick it came from, when it has one.
fn each(known: &Bindings, kind: &'static str, of: &str) -> Bindings {
    let mut inside = known.clone();
    inside.insert(
        selection::ITEM.into(),
        Binding {
            label: of.to_owned(),
            kind,
            capture: None,
        },
    );
    inside
}

/// A change to each picked character can read what that one was given.
pub(super) fn about_target(step: &Value, known: &Bindings) -> Bindings {
    match step["target"]["picked"].as_str() {
        Some(name) => each(known, "seat", name),
        None => known.clone(),
    }
}

/// The key a chooser uses for a target or a sum over something picked.
pub(super) fn key_of(node: &Value) -> Option<String> {
    let name = node["picked"].as_str()?;
    Some(format!("picked/{name}/{}", through(node, "slot")))
}

pub(super) fn in_scope(known: &Bindings) -> bool {
    known.contains_key(selection::ITEM)
}

impl Editor<'_> {
    /// The step that picked something under this name.
    fn pick_step(&self, name: &str) -> Value {
        let mut found = Value::Null;
        let steps = self.proc["steps"].as_array().map(Vec::as_slice);
        all_steps(steps.unwrap_or_default(), &mut |step| {
            if matches!(
                through(step, "op"),
                "select" | "gather" | "contest" | "grade" | "pay" | "spin"
            ) && step["as"] == name
            {
                found = step.clone();
            }
        });
        found
    }

    /// Each pick, and each job things were given in it.
    fn picks(&self, known: &Bindings, kind: Option<&str>) -> Vec<(String, String, Value)> {
        let mut rows = vec![];
        for (name, row) in picked(known) {
            if kind.is_some_and(|kind| row.kind != kind) {
                continue;
            }
            let mut add = |label: String, node: Value| {
                rows.push((key_of(&node).unwrap_or_default(), label, node));
            };
            add(format!("Each of {}", row.label), json!({"picked": name}));
            let step = self.pick_step(name);
            let slots = step["slots"].as_array().into_iter().flatten();
            for slot in slots.filter(|_| step["how"] == "assign") {
                let id = through(slot, "id");
                let job = slot["label"].as_str().unwrap_or(id);
                add(
                    format!("{} · {job}", row.label),
                    json!({"picked": name, "slot": id}),
                );
            }
        }
        rows
    }

    /// The characters an earlier step picked, for a step that changes someone.
    pub(super) fn picked_seats(&self, known: &Bindings) -> Vec<(String, Value, String)> {
        let rows = self.picks(known, Some("seat")).into_iter();
        rows.map(|(key, label, node)| (key, node, label)).collect()
    }

    /// The first sum this step could work out over something picked.
    pub(super) fn first_sum(&self, known: &Bindings) -> Option<Value> {
        let (name, _) = picked(known).next()?;
        Some(json!({"picked": name}))
    }

    /// What one thing of a collection holds that a rule can read.
    fn held_by_each(&self, known: &Bindings, kind: &str) -> Vec<(String, String)> {
        let Some(each) = known.get(selection::ITEM) else {
            return vec![];
        };
        let worked = |rows: &mut Vec<(String, String)>| {
            for row in self.definitions("derived") {
                if row["type"].as_str().unwrap_or("number") == kind {
                    rows.push((format!("derived.{}", pid(row)), label_of(row)));
                }
            }
        };
        if kind == "boolean" {
            let mut rows = vec![];
            if each.kind == "seat" {
                worked(&mut rows);
                let has = self.definitions("conditions");
                rows.extend(has.map(|row| {
                    (
                        format!("condition.{}", pid(row)),
                        format!("Is {}", label_of(row)),
                    )
                }));
            }
            return rows;
        }
        let named = |group: &str, sort: &str| -> Vec<(String, String)> {
            (self.definitions(group))
                .map(|row| (format!("{sort}.{}", pid(row)), label_of(row)))
                .collect()
        };
        let mut rows = match each.kind {
            "seat" => {
                let mut rows = named("resources", "resource");
                rows.extend(named("tracks", "track"));
                worked(&mut rows);
                rows
            }
            "region" => choices(&[("worth", "What it is worth")]),
            "card" => {
                let doc = Value::Object(self.doc.clone());
                (crate::procedure_ui::piles::icon_options(&doc).into_iter())
                    .map(|(id, label)| (format!("icon.{id}"), label))
                    .chain([
                        ("place".to_string(), "Its place in the pile".to_string()),
                        (
                            "bonus".to_string(),
                            "Whether it came as a bonus card (1 or 0)".to_string(),
                        ),
                    ])
                    .collect()
            }
            _ => {
                let mut rows = choices(&[("face", "The number it shows"), ("sides", "Its sides")]);
                let symbols = self.symbols().into_iter();
                let symbols = symbols.filter(|(id, _)| id != "blank");
                rows.extend(symbols.map(|(id, label)| (format!("symbol.{id}"), label)));
                rows
            }
        };
        let made = self.pick_step(&each.label);
        if made["how"] == "share" {
            rows.insert(0, ("amount".into(), "The amount it was given".into()));
        }
        if made["op"] == "contest" {
            let own = choices(&[("amount", "Its score"), ("place", "Its place, from one")]);
            rows.splice(0..0, own);
        }
        rows
    }

    /// What a new rule about each thing starts by reading.
    pub(super) fn first_held(&self, known: &Bindings, kind: &str) -> Option<Value> {
        let (id, _) = self.held_by_each(known, kind).into_iter().next()?;
        Some(json!({"item": id}))
    }

    /// Something that each thing in the collection holds.
    pub(super) fn of_each(
        &self,
        site: &Site,
        node: &Value,
        known: &Bindings,
        kind: &str,
        store: impl Fn(&mut Studio, Value) + Clone + 'static,
    ) -> El {
        chooser(
            self.s,
            self.k,
            &site.key("item"),
            "Read",
            &self.held_by_each(known, kind),
            through(node, "item"),
            move |s, id| store(s, json!({"item": id})),
        )
    }

    /// A number worked out over what was picked.
    pub(super) fn sum_of(
        &self,
        site: &Site,
        node: &Value,
        known: &Bindings,
        store: impl Fn(&mut Studio, Value) + Clone + 'static,
    ) -> El {
        let rows = self.picks(known, None);
        let listed: Vec<_> = (rows.iter())
            .map(|(key, label, _)| (key.clone(), label.clone()))
            .collect();
        let keep = store.clone();
        let now = key_of(node).unwrap_or_default();
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("picked"),
            "Work it out over",
            &listed,
            &now,
            move |s, pick| {
                if let Some((_, _, node)) = rows.iter().find(|(key, _, _)| key == pick) {
                    keep(s, node.clone());
                }
            },
        ));
        let name = through(node, "picked");
        let kind = known.get(&selection::ledger(name)).map(|row| row.kind);
        let inside = each(known, kind.unwrap_or("seat"), name);
        let first = self.first_held(&inside, "number");
        let old = node.clone();
        panel = panel.child(chooser(
            self.s,
            self.k,
            &site.key("do"),
            "Take",
            &choices(DOES),
            node["do"].as_str().unwrap_or("count"),
            move |s, does| {
                let mut next = old.clone();
                next["do"] = json!(does);
                if does == "count" {
                    next.as_object_mut().map(|row| row.remove("of"));
                } else if next["of"].is_null() {
                    next["of"] = first.clone().unwrap_or_else(|| json!({"item": "amount"}));
                }
                store(s, next);
            },
        ));
        if node["of"].is_null() {
            return panel;
        }
        panel.child(self.expression(
            site,
            "of",
            "Read from each",
            &node["of"],
            &inside,
            "number",
            0,
        ))
    }

    /// The fields of a step that picks, with a shape of their own.
    pub(super) fn composing(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
        known: &Bindings,
    ) -> El {
        match key {
            "from" | "without" => self.look_through(site, step, key, label, known),
            "where" | "by" | "same" => {
                let held = sources(&step["from"]);
                let (first, of) = match held.first() {
                    Some(source) => (
                        kind_of(source, known),
                        source.strip_prefix("list.").unwrap_or(""),
                    ),
                    None => (None, ""),
                };
                let inside = each(known, first.unwrap_or("seat"), of);
                let held = self.first_held(&inside, "number");
                let start = match key {
                    "where" => json!({"calc": "gte",
                        "of": [held.unwrap_or_else(|| literal("number", 0)), literal("number", 1)]}),
                    _ => held.unwrap_or_else(|| literal("number", 0)),
                };
                self.maybe(site, step, key, label, &inside, start)
            }
            "value" => self
                .expression(site, key, label, &step[key], known, "number", 0)
                .key(site.key(key)),
            "bands" => self.bands(site, step, known),
            "count" | "sides" | "bonus" | "success_at" | "against" => {
                let held = sources(&step["from"]);
                let of = held.first().and_then(|source| source.strip_prefix("list."));
                let inside = each(known, "seat", of.unwrap_or(""));
                if key == "bonus" {
                    let start = self.first_held(&inside, "number");
                    let start = start.unwrap_or_else(|| literal("number", 1));
                    return self.maybe(site, step, key, label, &inside, start);
                }
                let start = if key == "sides" { 6 } else { 1 };
                self.expression(site, key, label, &step[key], &inside, "number", start)
                    .key(site.key(key))
            }
            "slots" => self.jobs(site, step),
            "ask" => self.who_picks(site, step, label, known),
            "of" => {
                let rows: Vec<_> = picked(known)
                    .map(|(name, row)| (name.to_owned(), row.label.clone()))
                    .collect();
                let place = site.clone();
                chooser(
                    self.s,
                    self.k,
                    &site.key("of"),
                    label,
                    &rows,
                    through(step, "of"),
                    move |s, id| place.put(s, "of", json!(id)),
                )
            }
            "total" => self
                .expression(site, key, label, &step[key], known, "number", 1)
                .key(site.key(key)),
            _ => {
                let start = if key == "size" { 2 } else { 1 };
                self.maybe(site, step, key, label, known, literal("number", start))
            }
        }
    }

    /// A rule or a number the author may leave out.
    pub(super) fn maybe(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
        known: &Bindings,
        start: Value,
    ) -> El {
        let place = site.clone();
        if step[key].is_null() {
            return press(
                self.k,
                &format!("{label}…"),
                site.key(key),
                false,
                move |s| place.put(s, key, start.clone()),
            );
        }
        let kind = match key {
            "where" | "when" => "boolean",
            _ => "number",
        };
        column()
            .child(self.expression(site, key, label, &step[key], known, kind, 0))
            .child(press(
                self.k,
                &format!("Remove: {}", label.to_lowercase()),
                site.key(key),
                false,
                move |s| place.put(s, key, Value::Null),
            ))
    }

    /// The collections to look through. One step holds things of one kind.
    fn look_through(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
        known: &Bindings,
    ) -> El {
        let mut rows = choices(&[
            ("others", "The other characters"),
            ("everyone", "Every character"),
            ("self", "The acting character"),
            ("target", "Whoever this is aimed at"),
        ]);
        for (key, label) in self.answerers(known) {
            if let Some(answer) = key.strip_prefix("asked/") {
                rows.push((format!("asked.{}", answer.replace('/', ".")), label));
            }
        }
        if self
            .doc
            .get("journeys")
            .is_some_and(|row| row["fight"].is_object())
        {
            rows.push(("foes".into(), "Foes here".into()));
        }
        for zone in self.definitions("zones") {
            let id = pid(zone);
            rows.push((format!("zone.{id}"), format!("Cards in {}", label_of(zone))));
            let doc = Value::Object(self.doc.clone());
            if enedi_core::card_ties::in_play(&doc, &id) {
                let name = label_of(zone);
                rows.push((
                    format!("under.{id}"),
                    format!("Cards under those in {name}"),
                ));
                if zone["owner"] == "personal" {
                    let text = format!("Cards of other players in {name}");
                    rows.push((format!("theirs.{id}"), text));
                }
            }
        }
        for board in self.definitions("boards") {
            if board["regions"]
                .as_array()
                .is_some_and(|rows| !rows.is_empty())
            {
                let name = through(board, "name");
                rows.push((
                    format!("regions.{}", pid(board)),
                    format!("Regions of {name}"),
                ));
            }
        }
        for (id, row) in known.iter().filter(|(_, row)| row.capture == Some("roll")) {
            rows.push((format!("roll.{id}"), format!("Dice of {}", row.label)));
        }
        for (name, row) in picked(known) {
            rows.push((format!("list.{name}"), format!("Picked · {}", row.label)));
        }
        if step["op"] == "contest" {
            // Only characters throw dice.
            rows.retain(|(id, _)| kind_of(id, known) == Some("seat"));
        }
        let held = |field: &str| -> Vec<String> {
            let held = sources(&step[field]).into_iter();
            held.map(str::to_owned).collect()
        };
        let looks = held("from");
        let kind = looks.first().and_then(|source| kind_of(source, known));
        if key == "without" {
            // Only what could be in there is worth leaving out.
            rows.retain(|(id, _)| {
                kind_of(id, known) == kind
                    && !looks.contains(id)
                    && !matches!(id.as_str(), "others" | "everyone")
            });
            if rows.is_empty() {
                return column().key(site.key(key));
            }
        }
        let kinds: BTreeMap<String, Option<&'static str>> = (rows.iter())
            .map(|(id, _)| (id.clone(), kind_of(id, known)))
            .collect();
        let chosen = held(key);
        let (current, place) = (chosen.clone(), site.clone());
        column().key(site.key(key)).child(pickers::choice_chips(
            self.k,
            label,
            &site.key(key),
            &rows,
            &chosen,
            move |s, id| {
                let mut next = current.clone();
                if let Some(at) = next.iter().position(|row| row == id) {
                    next.remove(at);
                } else {
                    // Cards and characters are not picked in one go.
                    next.retain(|row| kinds.get(row) == kinds.get(id));
                    next.push(id.to_owned());
                }
                let next = match next.as_slice() {
                    [] => Value::Null,
                    [one] => json!(one),
                    several => json!(several),
                };
                place.put(s, key, next);
            },
        ))
    }

    /// The jobs a player hands out, and how many things each takes.
    fn jobs(&self, site: &Site, step: &Value) -> El {
        let list = site.child("slots");
        let rows = step["slots"].as_array().cloned().unwrap_or_default();
        let mut panel = column().child(shell::kicker(self.k, "Jobs to hand out"));
        for (i, job) in rows.iter().enumerate() {
            let at = list.child(i);
            let place = at.clone();
            panel = panel.child(self.words(
                &at.key("label"),
                "Name of the job",
                through(job, "label"),
                move |s, words| place.put(s, "label", json!(words)),
            ));
            for (key, label) in [("least", "Takes at least"), ("most", "Takes at most")] {
                let place = at.clone();
                panel = panel.child(pickers::number_opt(
                    self.k,
                    self.s,
                    &at.key(key),
                    label,
                    job[key].as_i64(),
                    0..=99,
                    true,
                    move |s, n| place.put(s, key, n.map_or(Value::Null, |n| json!(n))),
                ));
            }
            let all = list.clone();
            panel = panel.child(press(
                self.k,
                "Remove this job",
                at.key("remove"),
                false,
                move |s| all.drop_row(s, i),
            ));
        }
        let new = (1..)
            .map(|n| format!("job-{n}"))
            .find(|id| rows.iter().all(|row| row["id"] != id.as_str()))
            .unwrap_or_default();
        let place = site.clone();
        panel.child(press(
            self.k,
            "Add a job",
            site.key("slots"),
            false,
            move |s| {
                place.push(
                    s,
                    "slots",
                    json!({"id": new, "label": pretty(&new), "most": 1}),
                )
            },
        ))
    }

    /// The results a number can give, looked at from the top of the list down.
    fn bands(&self, site: &Site, step: &Value, known: &Bindings) -> El {
        let list = site.child("bands");
        let rows = step["bands"].as_array().cloned().unwrap_or_default();
        let mut panel = column()
            .child(shell::kicker(self.k, "Results, best first"))
            .child(shell::prose(
                self.k,
                "The first one that fits is the result. Give the last one no number, so it takes the rest.",
            ));
        for (i, row) in rows.iter().enumerate() {
            let at = list.child(i);
            let place = at.clone();
            panel = panel
                .child(self.words(
                    &at.key("label"),
                    "Name of the result",
                    through(row, "label"),
                    move |s, words| place.put(s, "label", json!(words)),
                ))
                .child(self.maybe(
                    &at,
                    row,
                    "from",
                    "From this number up",
                    known,
                    literal("number", 1),
                ))
                .child(self.maybe(
                    &at,
                    row,
                    "when",
                    "Also only when",
                    known,
                    literal("boolean", 1),
                ));
            if i > 0 {
                let all = list.clone();
                panel = panel.child(press(
                    self.k,
                    "Move this result up",
                    at.key("up"),
                    false,
                    move |s| {
                        all.edit(s, |rows| {
                            if let Some(rows) = rows.as_array_mut().filter(|rows| i < rows.len()) {
                                rows.swap(i, i - 1);
                            }
                        });
                    },
                ));
            }
            let all = list.clone();
            panel = panel.child(press(
                self.k,
                "Remove this result",
                at.key("remove"),
                false,
                move |s| all.drop_row(s, i),
            ));
        }
        let new = (1..)
            .map(|n| format!("result-{n}"))
            .find(|id| rows.iter().all(|row| row["id"] != id.as_str()))
            .unwrap_or_default();
        let place = site.clone();
        panel.child(press(
            self.k,
            "Add a result",
            site.key("bands"),
            false,
            move |s| {
                place.edit(s, |step| {
                    if !step["bands"].is_array() {
                        step["bands"] = json!([]);
                    }
                    if let Some(rows) = step["bands"].as_array_mut() {
                        // The best result stays on top, so a new one starts there.
                        rows.insert(0, band(&new, 1));
                    }
                });
            },
        ))
    }

    /// The grades given so far, each with the results it can give.
    fn grades(&self, known: &Bindings) -> Vec<(String, String, Value)> {
        let mut rows = vec![];
        for (id, row) in known.iter().filter(|(_, row)| row.kind == "grade") {
            let name = id.strip_prefix("graded.").unwrap_or(id);
            let step = self.pick_step(name);
            let results = match through(&step, "op") {
                "pay" => pay::ways(&step),
                "spin" => memory::came_up(&step),
                _ => contests::bands(&step),
            };
            for (band, label) in results {
                rows.push((
                    format!("{name}/{band}"),
                    format!("{} · {label}", row.label),
                    json!({"graded": name, "is": band}),
                ));
            }
        }
        rows
    }

    /// The first result a rule could ask about.
    pub(super) fn first_grade(&self, known: &Bindings) -> Option<Value> {
        self.grades(known).into_iter().next().map(|row| row.2)
    }

    /// Whether a grade gave one result.
    pub(super) fn which_result(
        &self,
        site: &Site,
        node: &Value,
        known: &Bindings,
        store: impl Fn(&mut Studio, Value) + Clone + 'static,
    ) -> El {
        let rows = self.grades(known);
        let listed: Vec<_> = (rows.iter())
            .map(|(key, label, _)| (key.clone(), label.clone()))
            .collect();
        chooser(
            self.s,
            self.k,
            &site.key("graded"),
            "The result is",
            &listed,
            &format!("{}/{}", through(node, "graded"), through(node, "is")),
            move |s, pick| {
                if let Some((_, _, node)) = rows.iter().find(|(key, _, _)| key == pick) {
                    store(s, node.clone());
                }
            },
        )
    }

    /// One seat chooses: the acting player, or one named by where it sits.
    pub(super) fn who_picks(&self, site: &Site, step: &Value, label: &str, known: &Bindings) -> El {
        let now = through(&step["ask"], "who");
        let place = site.clone();
        let panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("ask"),
            label,
            &choices(WHO),
            now,
            move |s, who| {
                place.edit(s, |step| {
                    if who.is_empty() {
                        step.as_object_mut().map(|step| step.remove("ask"));
                    } else {
                        step["ask"]["who"] = json!(who);
                    }
                })
            },
        ));
        if now.is_empty() {
            return panel;
        }
        let words = "Ask a player only when";
        let rule = literal("boolean", 1);
        panel.child(self.maybe(&site.child("ask"), &step["ask"], "when", words, known, rule))
    }
}
