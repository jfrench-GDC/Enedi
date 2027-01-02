//! The controls for making things, using them up and sharing out too little.
use super::*;
use enedi_core::economy;
use enedi_core::selection;
use fields::{Entry, Input};

const SHARES: &[(&str, &str)] = &[
    ("first", "First in line, first served"),
    ("turns", "One each, in turn"),
    ("full", "Only who can have it all"),
    ("everyone", "Nobody, unless all can"),
];
const FULL: &[(&str, &str)] = &[("lose", "The rest is lost"), ("stop", "They stop there")];
const RESTS: &[(&str, &str)] = &[
    ("keep", "Stays where it is"),
    ("largest", "To the closest share"),
    ("first", "To the first in line"),
];
const ORDER: &[(&str, &str)] = &[("highest", "Highest first"), ("lowest", "Lowest first")];
const TIES: &[(&str, &str)] = &[("first", "Round the table"), ("chance", "Chance decides")];

pub(super) fn entries() -> &'static [Entry] {
    const fn special(key: &'static str, label: &'static str) -> Entry {
        Entry {
            key,
            label,
            input: Input::Special,
        }
    }
    const fn first(
        key: &'static str,
        label: &'static str,
        rows: &'static [(&'static str, &'static str)],
    ) -> Entry {
        Entry {
            key,
            label,
            input: Input::First(rows),
        }
    }
    static PROVIDE: [Entry; 14] = [
        special("from", "Who takes part"),
        special("where", "Only those where"),
        special("without", "Leave out"),
        special("takes", "Each one uses up"),
        special("gives", "Each one gets"),
        special("times", "How many times each"),
        special("total", "Divide a whole between them"),
        first("rest", "What is left over", RESTS),
        first("how", "If too little", SHARES),
        special("by", "Put them in line by"),
        first("order", "Which comes first", ORDER),
        first("ties", "When equal", TIES),
        first("full", "If there is no room", FULL),
        Entry {
            key: "as",
            label: "Name of who was served",
            input: Input::Name,
        },
    ];
    &PROVIDE
}

pub(super) fn matters(step: &Value, key: &str) -> bool {
    match key {
        "how" => !step["takes"].is_null(),
        "order" | "ties" => !step["by"].is_null(),
        "rest" => !step["total"].is_null(),
        "full" => !step["gives"].is_null(),
        _ => true,
    }
}

pub(super) fn fresh(name: &str, resource: &str) -> Value {
    json!({"op":"provide", "as":name, "from":"everyone", "takes":[pay::cost(resource)]})
}

/// The step leaves who was served and who went short.
pub(super) fn bind(step: &Value, known: &mut Bindings) {
    let name = through(step, "as");
    if name.is_empty() {
        return;
    }
    let label = step["label"].as_str();
    let label = label.map_or_else(|| pretty(name), str::to_owned);
    for (name, label) in [
        (name.to_owned(), format!("{label}, who was served")),
        (economy::short(name), format!("{label}, who went short")),
    ] {
        let row = |kind| Binding {
            label: label.clone(),
            kind,
            capture: None,
        };
        known.insert(name.clone(), row("collection"));
        known.insert(selection::ledger(&name), row("seat"));
    }
}

/// The name of the step that left one of its two lists.
pub(super) fn step_name(list: &str) -> &str {
    list.strip_suffix(".short").unwrap_or(list)
}

/// What the number beside a name in one of those lists counts.
pub(super) fn times_of(list: &str) -> &'static str {
    match list.ends_with(".short") {
        true => "How many times it went without",
        false => "How many times it was served",
    }
}

pub(crate) fn sentence(step: &Value) -> String {
    let (takes, gives) = (!step["takes"].is_null(), !step["gives"].is_null());
    match (
        step["label"].as_str().filter(|words| !words.is_empty()),
        takes,
        gives,
    ) {
        (Some(words), _, _) => words.to_owned(),
        (_, true, true) => "Each one turns something into something else".into(),
        (_, false, true) => "Each one makes something".into(),
        _ => "Each one uses something up".into(),
    }
}

impl Editor<'_> {
    pub(super) fn providing(
        &self,
        site: &Site,
        step: &Value,
        key: &'static str,
        label: &str,
        known: &Bindings,
    ) -> El {
        if matches!(key, "from" | "without" | "where" | "by") {
            return self.composing(site, step, key, label, known);
        }
        let from = selection::sources(&step["from"]);
        let list = from.first().and_then(|source| source.strip_prefix("list."));
        let inside = compose::each(known, "seat", list.unwrap_or(""));
        if key == "times" {
            let start = self.first_held(&inside, "number");
            let start = start.unwrap_or_else(|| literal("number", 1));
            let label = match step["total"].is_null() {
                true => label,
                false => "How much each one counts for",
            };
            return self.maybe(site, step, key, label, &inside, start);
        }
        if key == "total" {
            return self.maybe(site, step, key, label, known, literal("number", 1));
        }
        let place = site.clone();
        if step[key].is_null() {
            let first = self.named("resources").into_iter().next();
            let first = first.map(|(id, _)| id).unwrap_or_default();
            return press(
                self.k,
                &format!("{label}…"),
                site.key(key),
                false,
                move |s| place.put(s, key, json!([pay::cost(&first)])),
            );
        }
        let mut panel = column()
            .child(shell::kicker(self.k, label))
            .child(self.costs(&site.child(key), &step[key], &inside));
        if let Some(words) = self.out_of_reach(step, key) {
            panel = panel.child(shell::prose(self.k, &words).key(site.child(key).key("shut")));
        }
        panel.child(press(
            self.k,
            &format!("Remove: {}", label.to_lowercase()),
            site.key(key),
            false,
            move |s| place.put(s, key, Value::Null),
        ))
    }

    /// Why a number in this list cannot be changed yet, and where to let it.
    fn out_of_reach(&self, step: &Value, key: &str) -> Option<String> {
        if selection::sources(&step["from"]) == ["self"] {
            return None;
        }
        let rows = step[key].as_array()?;
        let named = |row: &&Value| rows.iter().any(|cost| cost["resource"] == row["id"]);
        let shut = self.definitions("resources").find(|row| {
            named(row)
                && row["owner"].as_str().unwrap_or("personal") == "personal"
                && row["other_write"] != true
        })?;
        Some(format!(
            "Only its own player can change {}. Open it on the Tracks tab and let other players change it.",
            label_of(shut)
        ))
    }
}
