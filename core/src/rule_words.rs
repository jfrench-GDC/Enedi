//! What a rule says in words, and what it rests on.
//!
//! The words are read from the definition the engine runs. A field without
//! words of its own is still named with its value, so no executable field can
//! change and leave the text as it was.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::journeys;

/// Fields that hold no rule: names, credits and pictures.
pub(crate) const DRESS: &[&str] = &[
    "art", "credit", "group", "image", "label", "portrait", "source", "sources", "version",
];
/// The lists of a procedure document that a procedure can name a row of.
const NAMED: &[&str] = &[
    "resources",
    "tracks",
    "conditions",
    "zones",
    "dice",
    "blows",
    "cards",
    "tokens",
    "values",
    "instruments",
    "boards",
    "derived",
    "pots",
    "surfaces",
    "canvases",
    "props",
    "tricks",
    "groups",
    "climbs",
    "layouts",
];

/// The definition an owner such as `procedures.search` or `kit.items.lamp`
/// names, with everything that definition reads.
///
/// Two equal results mean that nothing which could change how the rule plays
/// has changed. Names and credits are left out.
pub fn basis(rules: &Value, owner: &str) -> Value {
    let whole = executable(rules);
    let rules = whole.as_ref().unwrap_or(rules);
    let (section, rest) = owner.split_once('.').unwrap_or((owner, ""));
    match section {
        "procedures" => procedure_basis(rules, rest),
        "rules" => rules["mechanics"][rest].clone(),
        "characters" => rows(rules, "characters")
            .find(|row| row["id"] == rest)
            .map(plain)
            .unwrap_or(Value::Null),
        "kit" | "world" => {
            let (table, id) = rest.split_once('.').unwrap_or((rest, ""));
            plain(&rules[section][table][id])
        }
        "journeys" => {
            let (list, id) = rest.split_once('.').unwrap_or((rest, ""));
            journey_rows(&rules["mechanics"]["procedures"])
                .into_iter()
                .find(|(kind, row)| *kind == list && row["id"] == id)
                .map(|(_, row)| plain(row))
                .unwrap_or(Value::Null)
        }
        _ => Value::Null,
    }
}

/// The rules with each travel, talk, kit, fight and card definition turned into
/// the procedure the table plays. `None` where there is none, or where the
/// section does not read yet.
fn executable(rules: &Value) -> Option<Value> {
    let document = &rules["mechanics"]["procedures"];
    if document["journeys"].is_null() {
        return None;
    }
    let kit = json!({
        "items": rules["kit"]["items"],
        "enemies": rules["kit"]["enemies"],
    });
    let whole = journeys::gather(document, &rules["world"], &kit).ok()?;
    let mut out = rules.clone();
    out["mechanics"]["procedures"] = journeys::expand(&whole).ok()?;
    Some(out)
}

/// Rules that nobody starts: what a clock, a turn, a status or the weather does.
const AUTOMATIC: &[&str] = &[
    "climates", "statuses", "tokens", "alarms", "beats", "tables",
];

fn journey_rows(document: &Value) -> Vec<(&'static str, &Value)> {
    let play = &document["journeys"];
    let lists = AUTOMATIC.iter().chain(&["slots", "items"]);
    lists
        .flat_map(|list| rows(play, list).map(move |row| (*list, row)))
        .collect()
}

/// A rule that comes from the travel, talk, kit, fight or card pages.
pub struct Derived {
    pub id: String,
    pub title: String,
    pub words: String,
    pub owner: String,
    /// Nobody starts it: a clock, a turn, a status or the weather does.
    pub automatic: bool,
}

/// Those rules, with a sentence for each.
pub fn derived(rules: &Value) -> Vec<Derived> {
    let Some(whole) = executable(rules) else {
        return Vec::new();
    };
    let mechanics = &whole["mechanics"];
    let document = &mechanics["procedures"];
    let words = Words { mechanics };
    let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_string();
    let titled = |row: &Value, list: &str| {
        let id = text(row, "id");
        Some(text(row, "label"))
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| journeys::label(document, list, &id))
    };
    let started = rows(document, "procedures")
        .filter(|row| !row["journey"].is_null())
        .map(|row| {
            let (id, title) = (text(row, "id"), titled(row, "procedures"));
            Derived {
                words: procedure(&title, row, mechanics),
                owner: format!("procedures.{id}"),
                automatic: false,
                id,
                title,
            }
        });
    let automatic = journey_rows(document)
        .into_iter()
        .filter(|(list, _)| AUTOMATIC.contains(list))
        .map(|(list, row)| {
            let id = text(row, "id");
            // A status takes its name from the list of conditions.
            let title = titled(
                row,
                if list == "statuses" {
                    "conditions"
                } else {
                    list
                },
            );
            Derived {
                words: words.automatic(&title, row),
                owner: format!("journeys.{list}.{id}"),
                automatic: true,
                id,
                title,
            }
        });
    started.chain(automatic).collect()
}

fn procedure_basis(rules: &Value, id: &str) -> Value {
    let mechanics = &rules["mechanics"];
    let document = &mechanics["procedures"];
    let Some(first) = rows(document, "procedures").find(|row| row["id"] == id) else {
        return Value::Null;
    };
    let mut words = BTreeSet::new();
    mentioned(&plain(first), &mut words);
    let mut found = Map::new();
    found.insert(format!("procedures.{id}"), plain(first));
    // A row can name another row, so look again until nothing new is found.
    loop {
        let mut added = Vec::new();
        let mut add = |key: String, value: Value| {
            if !value.is_null() && !found.contains_key(&key) {
                added.push((key, value));
            }
        };
        for row in rows(document, "procedures") {
            let name = row["id"].as_str().unwrap_or("");
            if words.contains(name) && calls(&words, name) {
                add(format!("procedures.{name}"), plain(row));
            }
        }
        for list in NAMED {
            for row in rows(document, list) {
                let name = row["id"].as_str().unwrap_or("");
                if words.contains(name) {
                    add(format!("{list}.{name}"), plain(row));
                }
            }
        }
        // A change names the value it changes, and never the other way round.
        for (at, row) in rows(document, "modifiers").enumerate() {
            let of = row["of"].as_array().into_iter().flatten();
            let mut names = of.chain([&row["on"]]).filter_map(Value::as_str);
            if names.any(|name| words.contains(name)) {
                add(format!("modifiers.{at:04}"), plain(row));
            }
        }
        for list in ["pool", "pools"] {
            for (name, value) in document[list].as_object().into_iter().flatten() {
                if words.contains(name) {
                    add(format!("{list}.{name}"), value.clone());
                }
            }
        }
        // An ending or an event watches a resource that this rule changes.
        for list in ["ends", "events"] {
            for (at, row) in rows(document, list).enumerate() {
                let watched = ["resource", "track"].iter().any(|key| {
                    row["when"][*key]
                        .as_str()
                        .is_some_and(|name| words.contains(name))
                });
                if watched {
                    add(format!("{list}.{at}"), plain(row));
                }
            }
        }
        for (list, row) in journey_rows(document) {
            let name = row["id"].as_str().unwrap_or("");
            // A clock this rule moves sets off its alarm, and a bonus that names
            // no rule raises every roll.
            let named = |value: &Value| value.as_str().is_some_and(|name| words.contains(name));
            let raises =
                rows(row, "bonuses").any(|bonus| empty(&bonus["to"]) || named(&bonus["to"]));
            if words.contains(name) || (list == "alarms" && named(&row["track"])) || raises {
                add(format!("journeys.{list}.{name}"), plain(row));
            }
        }
        // A blow reads the foe it lands on and the defences that answer it. A
        // card rule reads how the piles are filled and what a card sets off.
        for (kinds, section) in [
            (&["attack", "foe"][..], "fight"),
            (&["draw", "play", "buy", "commit", "pass"][..], "cards"),
        ] {
            if first["journey"]["kind"]
                .as_str()
                .is_some_and(|kind| kinds.contains(&kind))
            {
                add(
                    format!("journeys.{section}"),
                    plain(&document["journeys"][section]),
                );
            }
        }
        for (name, value) in mechanics.as_object().into_iter().flatten() {
            if name != "procedures" && words.contains(name) {
                add(format!("rules.{name}"), value.clone());
            }
        }
        if words.contains("reaction") {
            add(
                "rules.reactions_per_round".into(),
                mechanics["reactions_per_round"].clone(),
            );
        }
        for list in ["fields", "tracks"] {
            for row in rows(&rules["character"], list) {
                let name = row["id"].as_str().unwrap_or("");
                if words.contains(name) {
                    add(format!("character.{list}.{name}"), plain(row));
                }
            }
        }
        if added.is_empty() {
            return Value::Object(found);
        }
        for (key, value) in added {
            mentioned(&value, &mut words);
            found.insert(key, value);
        }
    }
}

/// Whether a step names the procedure. A resource can share its id.
fn calls(words: &BTreeSet<String>, id: &str) -> bool {
    words.contains(&format!("procedure:{id}"))
}

/// Every name a definition holds, and the last part of a name such as `resource.light`.
fn mentioned(value: &Value, words: &mut BTreeSet<String>) {
    match value {
        Value::String(text) => {
            words.insert(text.clone());
            for (at, _) in text.match_indices('.') {
                words.insert(text[at + 1..].to_string());
            }
        }
        Value::Array(items) => items.iter().for_each(|item| mentioned(item, words)),
        Value::Object(map) => {
            for (key, item) in map {
                if key == "procedure" {
                    if let Some(id) = item.as_str() {
                        words.insert(format!("procedure:{id}"));
                    }
                }
                mentioned(item, words);
            }
        }
        _ => {}
    }
}

/// A definition without its names and credits.
fn plain(value: &Value) -> Value {
    match value {
        Value::Object(map) => map
            .iter()
            .filter(|(key, item)| !DRESS.contains(&key.as_str()) && !item.is_null())
            .map(|(key, item)| (key.clone(), plain(item)))
            .collect(),
        Value::Array(items) => items.iter().map(plain).collect(),
        other => other.clone(),
    }
}

/// One engine value.
pub fn setting(key: &str, value: &Value) -> String {
    match value {
        Value::Object(_) | Value::Array(_) => format!("{key} starts at {}.", listed(value)),
        other => format!("{key} starts at {other}."),
    }
}

/// A character, a kit row or a world row, by the fields it holds.
pub fn row(title: &str, row: &Value) -> String {
    let facts: Vec<String> = row
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, value)| {
            !matches!(key.as_str(), "id" | "name")
                && !DRESS.contains(&key.as_str())
                && !empty(value)
        })
        .map(|(key, value)| format!("{} {}", spaced(key), listed(value)))
        .collect();
    if facts.is_empty() {
        format!("{title}.")
    } else {
        format!("{title}: {}.", facts.join("; "))
    }
}

/// A procedure: who may start it, when, what it costs and what each step does.
pub fn procedure(title: &str, row: &Value, mechanics: &Value) -> String {
    let words = Words { mechanics };
    let mut parts = Vec::new();
    if row["player_action"] == true {
        parts.push("a player can start this".into());
    }
    match row["actor"].as_str() {
        None | Some("self" | "") => {}
        Some(actor) => parts.push(format!("{} acts", spaced(actor))),
    }
    if let Some(when) = row["when"].as_str().filter(|when| !when.is_empty()) {
        parts.push(format!("used when: {}", when.trim_end_matches('.')));
    }
    if !empty(&row["available"]) {
        let when = words.value(&row["available"]);
        if when != "always" {
            parts.push(format!("only when {when}"));
        }
    }
    let answers: Vec<String> = rows(&row["responds"], "to")
        .filter_map(Value::as_str)
        .map(|to| match to.strip_prefix("response") {
            Some("") => "any answer".into(),
            Some(id) => spaced(id.trim_start_matches('.')),
            None => spaced(to),
        })
        .collect();
    if !answers.is_empty() {
        let must = match row["responds"]["must"] == true {
            true => "always answers",
            false => "can answer",
        };
        let mut line = format!("{must} {}", answers.join(" or "));
        if let Some(priority) = row["responds"]["priority"].as_i64() {
            line.push_str(&format!(" with priority {priority}"));
        }
        parts.push(line);
    }
    if crate::whole::wanted(&row["whole"]) {
        let most = crate::whole::measures(&row["whole"]).into_iter();
        let most: Vec<String> = most.map(|node| words.value(node)).collect();
        parts.push(match most.is_empty() {
            true => "starts only when it can be finished".into(),
            false => format!(
                "is finished in the way with the most {}",
                most.join(", then the most ")
            ),
        });
    }
    let costs: Vec<String> = rows(row, "cost")
        .map(|cost| {
            let price = match &cost["amount"] {
                Value::Object(_) => words.value(&cost["amount"]),
                other => listed(other),
            };
            format!("{price} {}", words.name("resource", &cost["resource"]))
        })
        .collect();
    if !costs.is_empty() {
        parts.push(format!("costs {}", costs.join(" and ")));
    }
    for input in rows(row, "inputs") {
        let mut line = format!("takes {}", listed(&input["name"]));
        let mut said = vec!["name"];
        if input["source"]["ref"].is_string() {
            line.push_str(&format!(" from {}", words.value(&input["source"])));
            said.push("source");
        }
        line.push_str(&rest(&words, input, &said));
        parts.push(line);
    }
    parts.extend(
        rows(row, "steps")
            .map(|step| words.step(step))
            .filter(|text| !text.is_empty()),
    );
    let outputs: Vec<String> = rows(row, "outputs")
        .map(|output| listed(&output["name"]))
        .collect();
    if !outputs.is_empty() {
        parts.push(format!("reports {}", outputs.join(", ")));
    }
    let mut said = vec![
        "id",
        "player_action",
        "actor",
        "when",
        "available",
        "responds",
        "whole",
        "cost",
        "inputs",
        "steps",
        "outputs",
    ];
    if !row["journey"].is_null() {
        // Every one of these is read above, or follows from the page it came from.
        said.extend(["automation_level", "journey"]);
    }
    let more = rest(&words, row, &said);
    if parts.is_empty() {
        format!("{title}{more}.")
    } else {
        format!("{title}: {}{more}.", parts.join("; "))
    }
}

/// The names and settings a sentence can use.
struct Words<'a> {
    mechanics: &'a Value,
}

impl Words<'_> {
    fn step(&self, step: &Value) -> String {
        let Some(op) = step["op"].as_str() else {
            return String::new();
        };
        let text = |key: &str| listed(&step[key]);
        let given = |key: &str| !empty(&step[key]);
        let amount = |key: &str| self.value(&step[key]);
        let mut said: Vec<&str> = Vec::new();
        let main = match op {
            "roll" => {
                said.extend(["count", "sides", "mode", "against", "modifiers"]);
                let count = match &step["count"] {
                    Value::Null => "1".into(),
                    count => self.value(count),
                };
                let family = step["instrument"] == "family";
                if family {
                    said.extend(["instrument", "family", "call"]);
                }
                let rolled = match (&step["sides"], count.chars().all(|ch| ch.is_ascii_digit())) {
                    (Value::Null, _) => "rolls".into(),
                    (Value::Number(sides), true) => format!("rolls {count}d{sides}"),
                    (sides, _) => format!("rolls {count} dice with {} sides", self.value(sides)),
                };
                let mut line = if family {
                    let call = format!("{} rule {}", text("family"), text("call"));
                    if count == "0" {
                        format!("uses the {call}")
                    } else {
                        format!("{rolled} for the {call}")
                    }
                } else {
                    rolled
                };
                for part in rows(step, "modifiers") {
                    line.push_str(&format!(" plus {}", self.value(&part["value"])));
                    line.push_str(&rest(self, part, &["value"]));
                }
                match step["mode"].as_str() {
                    None | Some("sum") => {}
                    Some(mode) => line.push_str(&format!(" and reads the {}", spaced(mode))),
                }
                if given("against") {
                    line.push_str(&format!(" against {}", amount("against")));
                }
                line
            }
            "read" => {
                said.extend(["roll", "reading", "at"]);
                format!("reads the {}", self.reading(&step["roll"], step))
            }
            "reroll" => {
                said.extend(["roll", "picked"]);
                match step["picked"].is_string() {
                    true => format!(
                        "rolls the dice of {} in {} again",
                        text("roll"),
                        text("picked")
                    ),
                    false => format!("rolls {} again", text("roll")),
                }
            }
            "compare" => {
                said.extend(["left", "right", "lower_wins"]);
                let lower = if step["lower_wins"] == true {
                    ", and the lower one wins"
                } else {
                    ""
                };
                format!(
                    "compares {} with {}{lower}",
                    amount("left"),
                    amount("right")
                )
            }
            "set" => {
                said.extend(["name", "value"]);
                let whether = if judges(&step["value"]) {
                    "whether "
                } else {
                    ""
                };
                format!("sets {} to {whether}{}", text("name"), amount("value"))
            }
            "adjust" | "advance" => {
                said.extend(["resource", "by", "track", "amount", "set", "target"]);
                let name = if given("track") {
                    self.name("track", &step["track"])
                } else {
                    self.name("resource", &step["resource"])
                };
                let name = if given("by") {
                    format!("{name} for {}", text("by"))
                } else {
                    name
                };
                let whose = if crate::selection::finds_seats(&step["target"]) {
                    format!("for {}, ", self.gave(&step["target"]))
                } else if given("target") {
                    format!("{}'s ", text("target"))
                } else {
                    String::new()
                };
                if step.get("set").is_some_and(|set| !set.is_null()) {
                    format!("sets {whose}{name} to {}", amount("set"))
                } else {
                    let verb = if op == "advance" {
                        "advances"
                    } else {
                        "changes"
                    };
                    format!("{verb} {whose}{name} by {}", amount("amount"))
                }
            }
            "condition" => {
                said.extend(["id", "target", "remove"]);
                let name = self.name("condition", &step["id"]);
                let who = if crate::selection::finds_seats(&step["target"]) {
                    self.gave(&step["target"])
                } else if given("target") {
                    text("target")
                } else {
                    "self".into()
                };
                if step["remove"] == true {
                    format!("takes {name} off {who}")
                } else {
                    format!("puts {name} on {who}")
                }
            }
            "choice" => {
                said.extend(["options", "prompt", "participant", "participants", "write"]);
                let sealed = self.sealed(step);
                if !sealed.is_empty() {
                    said.push("sealed");
                }
                let timed = self.timed(step);
                if !timed.is_empty() {
                    said.push("time");
                }
                let tells = self.tells(step);
                if !tells.is_empty() {
                    said.push("tell");
                }
                let who = if given("ask") {
                    said.push("ask");
                    self.seat_asked(&step["ask"])
                } else if given("participants") {
                    text("participants")
                } else if given("participant") {
                    text("participant")
                } else {
                    "the player".into()
                };
                let options: Vec<String> = rows(step, "options")
                    .map(|option| {
                        if option["each"] == "dice" {
                            return "a face of their dice".into();
                        }
                        if let Some(pile) = option["each"]
                            .as_str()
                            .and_then(|id| id.strip_prefix("zone."))
                        {
                            return format!("a card in {}", self.name("zone", &json!(pile)));
                        }
                        if option.get("each").is_some_and(crate::card_play::each) {
                            return "a card the trick allows".into();
                        }
                        if let Some(table) = option.get("each") {
                            return format!("any of {}", self.name("resource", table));
                        }
                        if empty(&option["label"]) {
                            listed(&option["id"]) + &rest(self, option, &["id"])
                        } else {
                            listed(&option["label"]) + &rest(self, option, &[])
                        }
                    })
                    .collect();
                let mut line = format!("asks {who}");
                if given("prompt") {
                    line.push_str(&format!(" \u{201c}{}\u{201d}", text("prompt")));
                }
                if !options.is_empty() {
                    line.push_str(&format!(" to choose {}", options.join(" or ")));
                }
                if given("write") {
                    line.push_str(&format!(
                        " to write up to {} characters",
                        listed(&step["write"])
                    ));
                }
                line + &sealed + &timed + &tells
            }
            "wait" => {
                said.extend(["kind", "procedure", "optional", "prompt"]);
                let mut line = String::from("waits for ");
                line.push_str(if step["optional"] == true {
                    "an optional "
                } else {
                    "a "
                });
                line.push_str(&text("kind"));
                if given("procedure") {
                    line.push_str(&format!(
                        " with {}",
                        self.name("procedure", &step["procedure"])
                    ));
                }
                if given("prompt") {
                    line.push_str(&format!(" \u{201c}{}\u{201d}", text("prompt")));
                }
                line
            }
            "call" => {
                said.extend(["procedure", "inputs"]);
                let mut line = format!("runs {}", self.name("procedure", &step["procedure"]));
                let given: Vec<String> = step["inputs"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(name, value)| format!("{name} {}", self.value(value)))
                    .collect();
                if !given.is_empty() {
                    line.push_str(&format!(" with {}", given.join(", ")));
                }
                line
            }
            "repeat" => {
                said.extend(["max", "steps", "stop_when", "over"]);
                let mut line = format!("repeats up to {} times", self.value(&step["max"]));
                if given("over") {
                    line.push_str(&format!(" over {}", self.value(&step["over"])));
                }
                if given("stop_when") {
                    line.push_str(&format!(" until {}", amount("stop_when")));
                }
                format!("{line} ({})", self.steps(&step["steps"]))
            }
            "unseal" => {
                said.extend(["asked", "whose", "next"]);
                let next = if step["next"] == true { "next " } else { "" };
                let whose = if step["whose"] == "self" {
                    "their own"
                } else {
                    "every"
                };
                format!("opens {whose} {next}sealed answer to {}", text("asked"))
            }
            "sketch" => {
                said.extend([
                    "do", "canvas", "layer", "by", "most", "whose", "quiet", "prompt", "none",
                ]);
                let mut on = text("canvas");
                if let Some(layer) = step["layer"].as_str() {
                    on.push_str(&format!(", on the layer {layer}"));
                }
                let whose = match step["whose"].as_str() {
                    Some("own") => "of the player\u{2019}s own",
                    Some("others") => "of somebody else",
                    _ => "of anyone",
                };
                let mut line = match step["do"].as_str().unwrap_or("draw") {
                    "choose" => format!("has the player point at a mark {whose} on {on}"),
                    "remove" => format!("has the player take a mark {whose} off {on}"),
                    "restore" => format!("has the player put a mark {whose} back on {on}"),
                    "count" => format!("counts the marks {whose} on {on}"),
                    _ => {
                        let who = match step["by"]["who"].as_str() {
                            None => "the player".to_string(),
                            Some(_) => self.seat_asked(&step["by"]),
                        };
                        let most = step["most"].as_i64().unwrap_or(1);
                        let words = match step["quiet"] == true {
                            true => ", without saying what it is",
                            false => "",
                        };
                        format!("has {who} draw up to {most} on {on}{words}")
                    }
                };
                if step["none"] == "skip" {
                    line.push_str(", or goes on when there is no mark");
                }
                line
            }
            "physical" => {
                said.extend(["do", "thing", "by", "agree", "prompt"]);
                let what = text("thing");
                let who = match step["by"]["who"].as_str() {
                    None | Some("self") => "the player".to_string(),
                    Some("gm") => "the GM".into(),
                    Some(_) => self.seat_asked(&step["by"]),
                };
                let mut line = match step["do"].as_str().unwrap_or("") {
                    "set_up" => format!("has {who} set up {what}"),
                    "stop" => format!("has {who} put {what} aside and describe how it stands"),
                    "resume" => format!("has {who} say whether {what} stands as it was left"),
                    "fall" => format!("loses {what}, until it is set up again"),
                    _ => format!("needs {what} on the table"),
                };
                if !step["agree"].is_null() {
                    let agree = self.seat_asked(&step["agree"]);
                    line.push_str(&format!(", and {agree} can object"));
                }
                line
            }
            "launch" => {
                said.extend(["do", "surface", "prompt", "wobble", "whose", "none"]);
                let board = text("surface");
                match step["do"].as_str().unwrap_or("push") {
                    "clear" => format!("clears {board}"),
                    "count" => {
                        let whose = match step["whose"].as_str().unwrap_or("own") {
                            "others" => "the others\u{2019} pieces",
                            "all" => "every piece",
                            _ => "the player\u{2019}s own pieces",
                        };
                        format!("counts what {whose} score on {board}")
                    }
                    _ => {
                        let mut line = format!("has the player push a piece along {board}");
                        if let Some(most) = step["wobble"].as_i64().filter(|most| *most > 0) {
                            line.push_str(&format!(", which can go up to {most}% astray"));
                        }
                        if step["none"] == "skip" {
                            line.push_str(", or goes on when there is no room");
                        }
                        line
                    }
                }
            }
            "observe" => {
                said.extend([
                    "prompt", "type", "unit", "range", "by", "agree", "judge", "corrects", "reason",
                ]);
                said.extend(["takes_back", "whose", "shown"]);
                self.observed(step)
            }
            "each_answer" => {
                said.extend(["asked", "order", "low_first", "rounds", "steps"]);
                let low = step["low_first"] == true;
                let order = match &step["order"] {
                    Value::Null => "in the order they sit".to_string(),
                    order if order == "time" => {
                        format!("{} answer first", if low { "slowest" } else { "quickest" })
                    }
                    order => {
                        let by = match order.get("by") {
                            Some(by) => self.value(by),
                            None => "answer".into(),
                        };
                        format!("{} {by} first", if low { "lowest" } else { "highest" })
                    }
                };
                let rounds = match step["rounds"] == true {
                    true => ", one answer from each at a time",
                    false => "",
                };
                format!(
                    "for each answer to {}, {order}{rounds} ({})",
                    text("asked"),
                    self.steps(&step["steps"])
                )
            }
            "branch" => {
                said.extend(["when", "then", "else"]);
                let mut line = format!("if {} ({})", amount("when"), self.steps(&step["then"]));
                if given("else") {
                    line.push_str(&format!(" otherwise ({})", self.steps(&step["else"])));
                }
                line
            }
            "commit" => "keeps what has happened so far".into(),
            "cancel" => {
                said.extend(["refund", "stop"]);
                let mut line = String::from("cancels the action");
                if given("refund") {
                    line.push_str(&format!(" and gives back {}", text("refund")));
                }
                if step["stop"] == true {
                    line.push_str(" and stops");
                }
                line
            }
            "draw" => {
                said.extend(["from", "to", "count"]);
                let count = if given("count") {
                    amount("count")
                } else {
                    "1".into()
                };
                format!(
                    "draws {count} from {} to {}",
                    self.name("zone", &step["from"]),
                    self.name("zone", &step["to"])
                )
            }
            "shuffle" => {
                said.extend(["zone", "into"]);
                let into = if given("into") {
                    format!(" into {}", self.name("zone", &step["into"]))
                } else {
                    String::new()
                };
                format!("shuffles {}{into}", self.name("zone", &step["zone"]))
            }
            "move" => {
                said.extend(["card", "from", "to"]);
                format!(
                    "moves {} from {} to {}",
                    self.card(&step["card"]),
                    self.name("zone", &step["from"]),
                    self.name("zone", &step["to"])
                )
            }
            "place" => {
                said.extend(["card", "zone", "new"]);
                let card = if step["new"] == true {
                    "a new card".into()
                } else {
                    self.card(&step["card"])
                };
                format!("puts {card} in {}", self.name("zone", &step["zone"]))
            }
            "amend" => {
                said.push("card");
                format!("rewrites {}", self.card(&step["card"]))
            }
            "reveal" => {
                said.extend(["card", "zone"]);
                let shown = if given("zone") {
                    self.name("zone", &step["zone"])
                } else {
                    self.card(&step["card"])
                };
                format!("shows {shown}")
            }
            "search" => {
                said.extend(["zone", "card"]);
                format!(
                    "looks in {} for {}",
                    self.name("zone", &step["zone"]),
                    self.card(&step["card"])
                )
            }
            "exchange" => {
                said.extend(["left", "right"]);
                format!(
                    "swaps {} and {}",
                    self.card(&step["left"]),
                    self.card(&step["right"])
                )
            }
            "exhaust" | "ready" => {
                said.push("card");
                let verb = if op == "ready" { "readies" } else { "exhausts" };
                format!("{verb} {}", self.card(&step["card"]))
            }
            "token_draw" => {
                said.extend(["from", "keep_in", "empty", "refill"]);
                let mut line = format!("draws a token from {}", self.name("zone", &step["from"]));
                if step["keep_in"] == true {
                    line.push_str(" and puts it straight back");
                }
                match step["empty"].as_str().unwrap_or("skip") {
                    "refuse" => line.push_str(", and cannot when it is empty"),
                    "refill" => {
                        let from = self.name("zone", &step["refill"]);
                        line.push_str(&format!(", filling it from {from} when it is empty"));
                    }
                    _ => {}
                }
                line
            }
            "token_transfer" => {
                said.extend(["token", "to"]);
                format!("gives {} to {}", amount("token"), text("to"))
            }
            "token_face" => {
                said.extend(["token", "face"]);
                format!("turns {} to {}", amount("token"), text("face"))
            }
            "token_return" => {
                said.extend(["token", "to"]);
                format!(
                    "returns {} to {}",
                    amount("token"),
                    self.name("zone", &step["to"])
                )
            }
            "face" => {
                said.extend(["new", "picked", "clear", "attribute"]);
                match (&step["new"], &step["clear"]) {
                    (Value::Bool(true), _) => "adds a new blank die".into(),
                    (_, Value::Bool(true)) => "blanks the chosen die face".into(),
                    _ => format!("adds {} to a die face", text("attribute")),
                }
            }
            "pool" => {
                said.push("gives");
                "rolls their own dice and counts what they show".into()
            }
            "react" => "spends a die on a reaction".into(),
            "strike" => "strikes".into(),
            "effect" => {
                said.push("id");
                format!("starts the effect {}", text("id"))
            }
            "emit" => {
                said.extend(["event", "for"]);
                format!("tells the {} {}", text("for"), spaced(&text("event")))
            }
            "end" => {
                said.push("outcome");
                format!("ends the game with {}", text("outcome"))
            }
            "unlock" => {
                said.push("ability");
                format!("unlocks {}", text("ability"))
            }
            "turn" => {
                said.push("do");
                match text("do").as_str() {
                    "again" => "gives another turn".into(),
                    "skip" => "takes the next turn away".into(),
                    "more" => {
                        said.push("kind");
                        format!("gives another {} action", text("kind"))
                    }
                    "choose_phase" => {
                        said.push("phase");
                        format!("chooses the {} phase", text("phase"))
                    }
                    "first" => "names who goes first next time round".into(),
                    "done" => "ends the turn once the action is over".into(),
                    "end_phase" => "ends the phase after this turn".into(),
                    _ => "ends the round after this turn".into(),
                }
            }
            "climb" if step["pass"] == true => {
                said.extend(["of", "pass"]);
                format!("passes in {}", self.name("climb", &step["of"]))
            }
            "climb" => {
                said.extend(["of", "cards"]);
                let climb = self.name("climb", &step["of"]);
                format!("plays {} to beat the last play in {climb}", text("cards"))
            }
            "lay" => {
                said.extend(["of", "cards", "onto"]);
                let layout = self.name("layout", &step["of"]);
                let onto = match &step["onto"] {
                    Value::Null => String::new(),
                    card => format!(", added to the group with {}", self.card(card)),
                };
                format!("lays {} down in {layout}{onto}", text("cards"))
            }
            "send" => {
                said.extend(crate::card_moves::KEYS);
                let (from, to) = (
                    self.name("zone", &step["from"]),
                    self.name("zone", &step["to"]),
                );
                let cards = match &step["cards"] {
                    cards if cards["all"] == true => format!("every card in {from}"),
                    cards if !cards["first"].is_null() => {
                        format!("the next {} of {from}", self.value(&cards["first"]))
                    }
                    _ => format!("{} from {from}", text("cards")),
                };
                let whose = match step["seat"].as_str() {
                    Some("target") => " of the target".into(),
                    Some("next") => " of the next player".into(),
                    Some("previous") => " of the player before".into(),
                    Some("others") => " of each other player".into(),
                    Some("everyone") => " of every player".into(),
                    _ if given("seat") => format!(" of {}", text("seat")),
                    _ => String::new(),
                };
                let place = match step["at"].as_str() {
                    Some("next") => ", to be drawn next".into(),
                    Some(side @ ("before" | "after")) => {
                        format!(", {side} {}", self.card(&step["beside"]))
                    }
                    _ => String::new(),
                };
                let turned = match step["turned"] == true {
                    true => ", in the opposite order",
                    false => "",
                };
                format!("puts {cards} in {to}{whose}{place}{turned}")
            }
            "board" => {
                said.extend(crate::boards::play::STEP_KEYS);
                let doc = &self.mechanics["procedures"];
                crate::boards::words::step(doc, step, &|node| self.value(node))
            }
            "seat" => {
                said.push("do");
                match text("do").as_str() {
                    "out" => "takes a character out of the game".into(),
                    "back" => "brings a character back into the game".into(),
                    "team" => {
                        said.push("team");
                        format!("puts a character in the team {}", text("team"))
                    }
                    "role" => {
                        said.push("role");
                        format!("makes a character the {}", text("role"))
                    }
                    "show" => "shows a role to the table".into(),
                    "give" => "gives a character to another player".into(),
                    "take" => "takes a character from another player".into(),
                    _ => "gives a character back to its own player".into(),
                }
            }
            "trick" => {
                said.extend(["trick", "card"]);
                let trick = self.name("trick", &step["trick"]);
                format!("plays {} to {trick}", self.card(&step["card"]))
            }
            "gather" => {
                said.extend([
                    "from", "without", "where", "same", "size", "by", "order", "take", "ties",
                ]);
                let mut line = format!("finds {}", self.collection(step));
                if given("same") {
                    line.push_str(&format!(" that share {}", self.value(&step["same"])));
                }
                if given("by") {
                    let first = if step["order"] == "lowest" {
                        "lowest"
                    } else {
                        "highest"
                    };
                    line.push_str(&format!(", {first} {} first", self.value(&step["by"])));
                }
                if given("take") {
                    line.push_str(&format!(", and keeps {}", self.value(&step["take"])));
                    line.push_str(match step["ties"].as_str().unwrap_or("") {
                        "all" => " with every tie",
                        "none" => " without a tie",
                        "chance" => " with a tie broken by chance",
                        _ => "",
                    });
                }
                line
            }
            "select" => {
                said.extend([
                    "from",
                    "without",
                    "where",
                    "how",
                    "least",
                    "most",
                    "total",
                    "each_least",
                    "each_most",
                    "spare",
                    "slots",
                    "ordered",
                    "prompt",
                    "none",
                    "ask",
                ]);
                let who = match given("ask") {
                    true => self.seat_asked(&step["ask"]),
                    false => "the player".into(),
                };
                let from = self.collection(step);
                let limit = |field: &str| self.value(&step[field]);
                let count = match (given("least"), given("most")) {
                    (true, true) => format!("{} to {} of ", limit("least"), limit("most")),
                    (true, false) => format!("at least {} of ", limit("least")),
                    (false, true) => format!("at most {} of ", limit("most")),
                    _ => String::new(),
                };
                match step["how"].as_str().unwrap_or("some") {
                    "share" => format!("{who} shares {} over {count}{from}", limit("total")),
                    "assign" => {
                        let slots = step["slots"].as_array().into_iter().flatten();
                        let names: Vec<String> = slots
                            .map(|slot| listed(slot.get("label").unwrap_or(&slot["id"])))
                            .collect();
                        format!("{who} gives {from} a job: {}", names.join(", "))
                    }
                    _ => format!("{who} chooses {count}{from}"),
                }
            }
            "contest" => {
                said.extend([
                    "from",
                    "without",
                    "where",
                    "count",
                    "sides",
                    "mode",
                    "success_at",
                    "bonus",
                    "lower_wins",
                    "keep",
                    "against",
                    "ties",
                ]);
                let mut line = format!(
                    "{} each roll {} dice of {} sides",
                    self.collection(step),
                    self.value(&step["count"]),
                    self.value(&step["sides"])
                );
                line.push_str(&match step["mode"].as_str().unwrap_or("sum") {
                    "highest" => ", taking the highest".to_string(),
                    "lowest" => ", taking the lowest".to_string(),
                    "successes" => {
                        format!(", counting those of {} up", self.value(&step["success_at"]))
                    }
                    _ => String::new(),
                });
                if given("bonus") {
                    line.push_str(&format!(", plus {}", self.value(&step["bonus"])));
                }
                let first = match step["lower_wins"] == true {
                    true => "lowest",
                    false => "highest",
                };
                let kept = match step["keep"].as_str().unwrap_or("all") {
                    "best" => format!("; the {first} score is kept"),
                    "worst" => format!("; the one furthest from the {first} is kept"),
                    "reached" => {
                        format!("; whoever reaches {} is kept", self.value(&step["against"]))
                    }
                    _ => format!("; {first} first"),
                };
                line.push_str(&kept);
                if matches!(step["keep"].as_str(), Some("best" | "worst")) {
                    line.push_str(match step["ties"].as_str().unwrap_or("all") {
                        "first" => ", the nearest seat first on a tie",
                        "none" => ", nobody on a tie",
                        "again" => ", and a tie is rolled again",
                        _ => ", with every tie",
                    });
                }
                line
            }
            "grade" => {
                said.extend(["value", "bands"]);
                let bands = step["bands"].as_array().into_iter().flatten();
                let bands: Vec<String> = bands
                    .map(|band| {
                        let mut line = listed(band.get("label").unwrap_or(&band["id"]));
                        if !band["from"].is_null() {
                            line.push_str(&format!(" from {}", self.value(&band["from"])));
                        }
                        if !band["when"].is_null() {
                            line.push_str(&format!(" when {}", self.value(&band["when"])));
                        }
                        line
                    })
                    .collect();
                format!(
                    "turns {} into {}",
                    self.value(&step["value"]),
                    bands.join(", or ")
                )
            }
            "spin" => {
                said.push("parts");
                let parts = step["parts"].as_array().into_iter().flatten();
                let parts: Vec<String> = parts
                    .map(|part| {
                        let mut line = listed(part.get("label").unwrap_or(&part["id"]));
                        if !part["width"].is_null() {
                            line.push_str(&format!(" ({} wide)", self.value(&part["width"])));
                        }
                        if !part["worth"].is_null() {
                            line.push_str(&format!(" worth {}", self.value(&part["worth"])));
                        }
                        line
                    })
                    .collect();
                format!("spins for {}", parts.join(", or "))
            }
            "respond" => {
                said.extend([
                    "event",
                    "amount",
                    "target",
                    "who",
                    "target_first",
                    "hide",
                    "prompt",
                ]);
                let who = match step["who"].as_str().unwrap_or("everyone") {
                    "target" => "whoever this is aimed at",
                    "next" => "the next player",
                    "previous" => "the player before",
                    "others" => "the other players",
                    _ => "every player",
                };
                let mut line = format!("lets {who} answer {}", text("event"));
                if given("amount") {
                    line.push_str(&format!(" of {}", self.value(&step["amount"])));
                }
                line
            }
            "affect" => {
                said.extend(["do", "amount", "to"]);
                match step["do"].as_str().unwrap_or("") {
                    "prevent" => format!("prevents {} of it", self.value(&step["amount"])),
                    "make" => format!("makes it {}", self.value(&step["amount"])),
                    "counter" => "stops it from happening".into(),
                    _ => match step["to"].as_str() {
                        Some("self") => "turns it on the player".into(),
                        Some(_) => "turns it back on whoever did it".into(),
                        None => format!("turns it on {}", self.gave(&step["to"])),
                    },
                }
            }
            "pay" => {
                said.extend(["ways", "may", "none", "prompt", "ask"]);
                let who = match given("ask") {
                    true => self.seat_asked(&step["ask"]),
                    false => "the player".into(),
                };
                let ways = step["ways"].as_array().into_iter().flatten();
                let ways: Vec<String> = ways
                    .map(|way| {
                        let mut line = self.costs(&way["costs"]);
                        if !way["when"].is_null() {
                            line.push_str(&format!(" when {}", self.value(&way["when"])));
                        }
                        line
                    })
                    .collect();
                let can = if step["may"] == true {
                    "can pay"
                } else {
                    "pays"
                };
                format!("{who} {can} {}", ways.join(", or "))
            }
            "pot" => {
                said.extend([
                    "do", "pot", "resource", "amount", "target", "costs", "extra",
                ]);
                let pot = text("pot");
                match step["do"].as_str().unwrap_or("") {
                    "add" => {
                        let amount = match given("amount") {
                            true => self.value(&step["amount"]),
                            false => "1".into(),
                        };
                        format!("puts {amount} {} into {pot}", text("resource"))
                    }
                    "take_back" => format!("takes the player's own share out of {pot}"),
                    "return" => format!("gives everyone their share of {pot} back"),
                    "lock" => format!("locks {pot}"),
                    _ => {
                        let mut line = format!("settles {pot}");
                        if given("costs") {
                            line.push_str(&format!(" for {}", self.costs(&step["costs"])));
                        }
                        if step["extra"] == "return" {
                            line.push_str(" and gives back what is left over");
                        }
                        line
                    }
                }
            }
            "recheck" => {
                said.extend(["of", "gone"]);
                let gone = match step["gone"].as_str().unwrap_or("drop") {
                    "again" => "asks again",
                    "stop" => "calls the action off",
                    _ => "leaves it out",
                };
                format!("checks {} again and {gone} if any is gone", text("of"))
            }
            "target" => {
                said.push("who");
                format!("chooses {} as the target", text("who"))
            }
            "journey" => {
                said.extend(["do", "roll", "prompt"]);
                self.journey(step, &mut said)
            }
            other => spaced(other),
        };
        said.push("op");
        let mut line = main;
        if let Some(name) = step["as"].as_str().filter(|_| op != "target") {
            said.push("as");
            line.push_str(&format!(" as {name}"));
        }
        line + &rest(self, step, &said)
    }

    /// A step that a travel, talk, kit, fight or card definition became.
    fn journey(&self, step: &Value, said: &mut Vec<&str>) -> String {
        let named = |list: &str, key: &str| {
            let id = step[key].as_str().unwrap_or("");
            journeys::label(&self.mechanics["procedures"], list, id)
        };
        let rolled = || match step["roll"].as_str() {
            Some(roll) => format!(" with {roll}"),
            None => String::new(),
        };
        match step["do"].as_str().unwrap_or("") {
            "apply" => {
                said.push("effects");
                self.effects(&step["effects"]) + &rolled()
            }
            "row" => {
                said.push("table");
                format!(
                    "applies the row of {} for {}",
                    named("tables", "table"),
                    listed(&step["roll"])
                )
            }
            "harm" => {
                said.extend(["resource", "amount", "to"]);
                let amount = self.value(&step["amount"]);
                let dice = step["roll"]
                    .as_str()
                    .map_or(String::new(), |roll| format!(" and {roll}"));
                let to = if step["to"] == "self" {
                    "the actor"
                } else {
                    "the target"
                };
                format!(
                    "harms {to}'s {} by {amount}{dice}",
                    named("resources", "resource")
                )
            }
            "boost" => {
                said.extend(["resource", "max", "adds"]);
                format!(
                    "lets the player spend up to {} {} for {} each",
                    listed(&step["max"]),
                    named("resources", "resource"),
                    listed(&step["adds"])
                )
            }
            "say" => {
                said.push("text");
                format!("tells the table \u{201c}{}\u{201d}", listed(&step["text"]))
            }
            "refund" => {
                said.push("resources");
                format!("gives back {}", listed(&step["resources"]))
            }
            "ruling" => {
                said.extend(["part", "attempt"]);
                match step["part"].as_str().unwrap_or("") {
                    "intent" => "asks what the player tries",
                    "test" => "rules which test fits",
                    "level" => "rules how hard it is",
                    "stakes" => "rules what is at stake",
                    "agree" => "asks whether the player goes through with it",
                    "again" => "goes by an earlier ruling",
                    _ => "keeps the ruling",
                }
                .into()
            }
            "power" => {
                said.extend(["part", "id"]);
                match step["part"].as_str().unwrap_or("") {
                    "learn" => "learns the power",
                    "ready" => "makes one use ready",
                    "whom" => "asks whom it is on",
                    "use" => "uses up what was ready",
                    "hold" => "begins to hold the power",
                    "rest" => "lets the power rest",
                    "which" => "asks which one ends",
                    _ => "lets the power go",
                }
                .into()
            }
            "craft" => {
                said.extend(["part", "id", "at"]);
                match step["part"].as_str().unwrap_or("") {
                    "start" => "asks for a new one or one worked out before",
                    "pick" => "asks for one part of it",
                    "whom" => "asks whom it is on",
                    "approve" => "asks the GM where an option needs it",
                    "terms" => "says the price, and is paid after a yes",
                    "name" => "asks what it is called",
                    "keep" => "keeps the design",
                    _ => "does what was put together",
                }
                .into()
            }
            "career" => {
                said.extend(["part", "id", "checked"]);
                match step["part"].as_str().unwrap_or("") {
                    "join" => "takes up the career",
                    "term" => "counts the term",
                    "leave" => "leaves the career",
                    "take" => "keeps the advance",
                    _ => "uses up the marks",
                }
                .into()
            }
            "bond" => {
                said.extend(["part", "id", "prompt", "roll"]);
                match step["part"].as_str().unwrap_or("") {
                    "with" | "whom" => "asks who it is with",
                    "words" => "asks for the player's own words",
                    "agree" => "asks whether they agree",
                    "make" => "makes the bond",
                    "spend" => "uses up part of the bond",
                    "reply" => "asks for their answer",
                    "settle" => "sees whether the bond still holds",
                    "end" => "ends the bond",
                    _ => "finds whose bond is called in",
                }
                .into()
            }
            "body" => {
                said.extend(["part", "injury"]);
                match step["part"].as_str().unwrap_or("") {
                    "injury" => "asks which injury is tended",
                    "mend" => "takes the injury away",
                    "dying" => "asks who is helped",
                    "help" => "keeps them from dying",
                    "dead" => "asks who is brought back",
                    "revive" => "brings them back",
                    "heir" => "asks who follows",
                    "name" => "asks what they are called",
                    _ => "hands on what is kept",
                }
                .into()
            }
            "tell" => {
                said.extend(["part", "scene"]);
                match step["part"].as_str().unwrap_or("") {
                    "add" => "asks what the player adds to the story",
                    "which" => "asks what the player puts another way",
                    "words" => "asks for the player's own words",
                    "when" => "asks when it happens",
                    "agree" => "asks whether the others agree",
                    _ => "keeps it once it is agreed",
                }
                .into()
            }
            "count" => {
                said.push("deed");
                "counts this use".into()
            }
            "defend" => {
                said.extend(["answers", "must"]);
                let may = if step["must"] == true { "has" } else { "lets" };
                format!(
                    "{may} the defender answer with {}",
                    listed(&step["answers"])
                )
            }
            "shield" => "lets a defence answer".into(),
            "part" => "lets the player choose a part of the target".into(),
            "foe" => "takes the foe's next move".into(),
            "equip" | "stow" | "give" | "charge" => {
                said.push("item");
                let verb = match step["do"].as_str() {
                    Some("equip") => "equips",
                    Some("stow") => "stows",
                    Some("give") => "gives away",
                    _ => "uses a charge of",
                };
                format!("{verb} {}", named("items", "item"))
            }
            "buy" => {
                said.push("market");
                "buys a card".into()
            }
            "commit" => {
                said.push("commit");
                "commits cards to the test".into()
            }
            "pass" => {
                said.push("pass");
                "gives a card to another player".into()
            }
            other => spaced(other),
        }
    }

    /// A rule that a clock, a turn, a status or the weather starts.
    fn automatic(&self, title: &str, row: &Value) -> String {
        let mut parts = Vec::new();
        if let Some(track) = row["track"].as_str() {
            let clock = self.name("track", &json!(track));
            parts.push(format!("when {clock} reaches {}", listed(&row["at"])));
        }
        if !row["turns"].is_null() {
            let turns = listed(&row["turns"]);
            parts.push(if row["once"] == true {
                format!("once, after {turns} turns")
            } else {
                format!("every {turns} turns")
            });
        }
        if !empty(&row["needs"]) {
            let needs = json!({"journey": {"needs": row["needs"]}});
            parts.push(format!("only when {}", self.value(&needs)));
        }
        if !empty(&row["dice"]) {
            let dice = &row["dice"];
            parts.push(format!("rolls {}d{}", dice["count"], dice["sides"]));
        }
        for part in rows(row, "rows") {
            let named = part["label"].as_str().filter(|label| !label.is_empty());
            let named = named.map_or(String::new(), |label| format!(" ({label})"));
            let does = self.effects(&part["gives"]);
            parts.push(format!("{} to {}{named}: {does}", part["from"], part["to"]));
        }
        for bonus in rows(row, "bonuses") {
            let to = match bonus["to"].as_str().filter(|to| !to.is_empty()) {
                Some(rule) => self.name("procedure", &json!(rule)),
                None => "every roll".into(),
            };
            parts.push(format!("adds {} to {to}", listed(&bonus["by"])));
        }
        if !empty(&row["gives"]) {
            parts.push(self.effects(&row["gives"]));
        }
        if !empty(&row["each_turn"]) {
            parts.push(format!(
                "as each turn ends, {}",
                self.effects(&row["each_turn"])
            ));
        }
        if !empty(&row["says"]) {
            parts.push(format!(
                "tells the table \u{201c}{}\u{201d}",
                listed(&row["says"])
            ));
        }
        if row["resets"] == true {
            parts.push("then the clock starts again".into());
        }
        let said = [
            "id",
            "track",
            "at",
            "turns",
            "once",
            "needs",
            "dice",
            "rows",
            "bonuses",
            "gives",
            "each_turn",
            "says",
            "resets",
        ];
        let more = rest(self, row, &said);
        if parts.is_empty() {
            format!("{title}{more}.")
        } else {
            format!("{title}: {}{more}.", parts.join("; "))
        }
    }

    fn effects(&self, list: &Value) -> String {
        let document = &self.mechanics["procedures"];
        let lines: Vec<String> = list
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| journeys::effect(document, row).unwrap_or_else(|| listed(row)))
            .collect();
        if lines.is_empty() {
            "nothing more".into()
        } else {
            lines.join(" and ")
        }
    }

    fn steps(&self, steps: &Value) -> String {
        let lines: Vec<String> = steps
            .as_array()
            .into_iter()
            .flatten()
            .map(|step| self.step(step))
            .collect();
        if lines.is_empty() {
            "nothing".into()
        } else {
            lines.join(", then ")
        }
    }

    /// How a question keeps its answers secret.
    fn sealed(&self, step: &Value) -> String {
        let sealed = &step["sealed"];
        if !sealed.is_object() {
            return String::new();
        }
        let mut line = String::from(", in secret");
        let (most, least) = crate::commitments::picks(step);
        if most > 1 {
            line.push_str(&match least == most {
                true => format!(", {most} in order"),
                false => format!(", {least} to {most} in order"),
            });
            if sealed["repeat"] == true {
                line.push_str(" with repeats");
            }
        }
        if sealed["amount"].is_object() {
            line.push_str(&format!(
                ", a number from {} to {}",
                self.value(&sealed["amount"]["from"]),
                self.value(&sealed["amount"]["to"])
            ));
        }
        if sealed["change"] == true {
            line.push_str(", changing it until they lock in");
        }
        if sealed["tells"] == "nothing" {
            line.push_str(", without showing who has answered");
        }
        if sealed["keep"] == true {
            line.push_str(", kept sealed until a rule opens it");
        }
        line
    }

    /// Who writes down what happened at the table, and who settles it.
    fn observed(&self, step: &Value) -> String {
        let who = |ask: &Value| match ask["who"].as_str() {
            None | Some("self") => "the player".to_string(),
            Some("gm") => "the GM".into(),
            Some(_) => self.seat_asked(ask),
        };
        let mut line = match step["corrects"].as_str() {
            Some(name) if step["takes_back"] == true => {
                format!("takes back the last correction of the result {name}")
            }
            Some(name) => format!("has {} correct the result {name}", who(&step["by"])),
            None => format!("has {} write down a result", who(&step["by"])),
        };
        line.push_str(&format!(" \u{201c}{}\u{201d}", listed(&step["prompt"])));
        if step["whose"] == "target" {
            line.push_str(", written down for the target");
        }
        if step["takes_back"] == true {
            // Nobody gives a new result.
        } else if step["type"] == "boolean" {
            line.push_str(", yes or no");
        } else {
            line.push_str(&format!(
                ", from {} to {}",
                self.value(&step["range"]["from"]),
                self.value(&step["range"]["to"])
            ));
            if let Some(unit) = step["unit"].as_str().filter(|unit| !unit.is_empty()) {
                line.push_str(&format!(" {unit}"));
            }
        }
        if step["reason"] == true {
            line.push_str(", with a reason");
        }
        if !step["agree"].is_null() {
            line.push_str(&format!(", and {} can object", who(&step["agree"])));
        }
        match step["judge"].as_str() {
            Some(judge) => {
                let judge = who(&json!({ "who": judge }));
                line.push_str(&format!(", settled by {judge} if they do not agree"));
            }
            None if !step["agree"].is_null() && step["corrects"].is_string() => {
                line.push_str(", and it stays as it was if they do not agree");
            }
            None if !step["agree"].is_null() => {
                line.push_str(", taken again if they do not agree");
            }
            None => {}
        }
        if step["shown"] == "asked" {
            line.push_str(", which only those who are asked can read");
        }
        line
    }

    /// Who hears an answer that is a message, and what it may not say.
    fn tells(&self, step: &Value) -> String {
        let tell = &step["tell"];
        if !tell.is_object() {
            return String::new();
        }
        let mut line = format!(", which only {} hears", self.seat_asked(tell));
        if let Some(most) = tell["most"].as_i64() {
            line.push_str(&format!(", in at most {most} words"));
        }
        if let Some(never) = tell["never"].as_array().filter(|rows| !rows.is_empty()) {
            let words: Vec<String> = never
                .iter()
                .map(|word| match word {
                    Value::String(word) => format!("\u{201c}{word}\u{201d}"),
                    node => self.value(node),
                })
                .collect();
            line.push_str(&format!(", without {}", words.join(", ")));
        }
        if tell["seen"] == "nothing" {
            line.push_str(", and nobody else learns that it was sent");
        }
        line
    }

    /// How long a question stays open, and what happens then.
    fn timed(&self, step: &Value) -> String {
        let time = &step["time"];
        if !time.is_object() {
            return String::new();
        }
        let mut line = match time["bank"].as_str() {
            Some(_) => format!(
                ", with the seconds they have in {}",
                self.name("resource", &time["bank"])
            ),
            None => format!(", within {} seconds", self.value(&time["limit"])),
        };
        if let Some(first) = time["first"].as_i64() {
            line.push_str(&match first {
                1 => ", until one has answered".to_string(),
                _ => format!(", until {first} have answered"),
            });
        }
        line.push_str(&match &time["out"] {
            Value::Null => ", and whoever is too late sits out".to_string(),
            out => format!(", and {} if time runs out", listed(out)),
        });
        if time["away"] == "run" {
            line.push_str(", also while a player is away");
        }
        if let Some(grace) = time["grace"].as_i64().filter(|grace| *grace > 0) {
            line.push_str(&format!(
                ", with {grace} seconds more for a slow connection"
            ));
        }
        match time["pause"].as_str() {
            Some("anyone") => line.push_str(", and anyone may stop the clock"),
            Some("nobody") => line.push_str(", and nobody may stop the clock"),
            _ => {}
        }
        line
    }

    /// Which seat a question goes to.
    fn seat_asked(&self, ask: &Value) -> String {
        let who = match ask["who"].as_str().unwrap_or("") {
            "target" => "whoever this is aimed at".into(),
            "next" => "the next seat".into(),
            "previous" => "the seat before".into(),
            "others" => "every other seat".into(),
            "team" => "the rest of the team".into(),
            "rivals" => "every seat outside the team".into(),
            _ => "every seat".to_string(),
        };
        let when = match &ask["when"] {
            Value::Null => String::new(),
            rule => format!(" with {}", self.value(rule)),
        };
        let none = match &ask["none"] {
            Value::Null => String::new(),
            answer => format!(" ({} if there is nobody)", listed(answer)),
        };
        format!("{who}{when}{none}")
    }

    /// What a step picks from, and which of it fits.
    fn collection(&self, step: &Value) -> String {
        let names = |from: &Value| -> String {
            let names: Vec<String> = crate::selection::sources(from)
                .into_iter()
                .map(|source| match source.split_once('.') {
                    _ if source == "others" => "the other seats".into(),
                    _ if source == "everyone" => "every seat".into(),
                    _ if source == "foes" => "the foes here".into(),
                    _ if source == "self" => "the acting character".into(),
                    _ if source == "target" => "whoever this is aimed at".into(),
                    Some(("asked", answer)) => match answer.split_once('.') {
                        Some((id, gave)) => {
                            format!("whoever said {} to {}", spaced(gave), spaced(id))
                        }
                        None => format!("whoever answered {}", spaced(answer)),
                    },
                    Some(("zone", id)) => self.name("zone", &serde_json::json!(id)),
                    Some(("roll", id)) => format!("the dice of {}", spaced(id)),
                    Some(("regions", id)) => {
                        let doc = &self.mechanics["procedures"];
                        let board = serde_json::json!({ "board": id });
                        format!("the regions of {}", crate::boards::play::name(doc, &board))
                    }
                    Some((_, id)) => spaced(id),
                    None => spaced(source),
                })
                .collect();
            names.join(" and ")
        };
        let mut line = names(&step["from"]);
        if !step["without"].is_null() {
            line.push_str(&format!(" except {}", names(&step["without"])));
        }
        if !step["where"].is_null() {
            line.push_str(&format!(" with {}", self.value(&step["where"])));
        }
        line
    }

    /// A bundle of costs, in words.
    fn costs(&self, costs: &Value) -> String {
        let costs = costs.as_array().into_iter().flatten();
        let parts: Vec<String> = costs
            .map(|cost| {
                let amount = match &cost["amount"] {
                    Value::Null => "1".into(),
                    node => self.value(node),
                };
                format!("{amount} {}", listed(&cost["resource"]))
            })
            .collect();
        match parts.is_empty() {
            true => "nothing".into(),
            false => parts.join(" and "),
        }
    }

    /// The seats that gave an answer.
    fn gave(&self, node: &Value) -> String {
        if let Some(name) = node["event"].as_str() {
            let named = if name.is_empty() {
                "what it answers".into()
            } else {
                spaced(name)
            };
            return match node["who"] == "by" {
                true => format!("whoever brought about {named}"),
                false => format!("whoever {named} is about"),
            };
        }
        if let Some(name) = node["picked"].as_str() {
            let job = node["slot"].as_str();
            let job = job.map(|slot| format!(" for {}", spaced(slot)));
            return format!("each of {}{}", spaced(name), job.unwrap_or_default());
        }
        match &node["gave"] {
            Value::Null => format!("the seats asked {}", listed(&node["asked"])),
            answer => format!(
                "the seats that answered {} to {}",
                listed(answer),
                listed(&node["asked"])
            ),
        }
    }

    /// How often something was done, by whom and since when.
    fn counted(&self, node: &Value) -> String {
        let every = node["done"] == crate::history::ANY;
        let what = match &node["done"] {
            _ if every => "actions".to_string(),
            Value::Array(rows) => {
                let names = rows.iter().map(|id| self.name("procedure", id));
                names.collect::<Vec<_>>().join(" or ")
            }
            one => self.name("procedure", one),
        };
        let different = if node["distinct"] == true {
            "different "
        } else {
            ""
        };
        let who = match node["by"].as_str().unwrap_or("self") {
            "others" => "the other players have",
            "anyone" => "anyone has",
            _ => "the player has",
        };
        let since = match &node["since"] {
            Value::Object(since) => {
                let id = since.get("played").unwrap_or(&Value::Null);
                format!("since {} was last played", self.name("procedure", id))
            }
            since => match since.as_str().unwrap_or("game") {
                "turn" => "this turn".into(),
                "phase" => "this phase".into(),
                "round" => "this round".into(),
                _ => "this game".into(),
            },
        };
        format!("the number of {different}{what} {who} finished {since}")
    }

    /// A literal, a name, a reading of a roll, or arithmetic.
    fn value(&self, value: &Value) -> String {
        let Some(map) = value.as_object() else {
            return listed(value);
        };
        if let Some(lit) = map.get("lit") {
            return listed(lit);
        }
        if let Some(name) = map.get("ref").and_then(Value::as_str) {
            let named = self.reference(name);
            if let Some(by) = map.get("by") {
                return format!("{named} for {}", self.value(by));
            }
            return if map.contains_key("reading") {
                format!("the {}", self.read_words(&named, value))
            } else {
                named
            };
        }
        if let Some(roll) = map.get("read") {
            return format!("the {}", self.reading(roll, value));
        }
        if let Some(field) = map.get("item").and_then(Value::as_str) {
            return match field.split_once('.') {
                Some((sort, id)) => {
                    format!("its {}", self.name(sort, &serde_json::json!(id)))
                }
                None => format!("its {}", spaced(field)),
            };
        }
        if let Some(name) = map.get("event").and_then(Value::as_str) {
            let named = if name.is_empty() {
                "what it answers".into()
            } else {
                spaced(name)
            };
            return match value["what"].as_str().unwrap_or("amount") {
                "was" => format!("the first amount of {named}"),
                "prevented" => format!("how much of {named} was prevented"),
                "countered" => format!("{named} was stopped"),
                "at_me" => format!("{named} is about the player"),
                "by_me" => format!("the player brought about {named}"),
                _ => format!("the amount of {named}"),
            };
        }
        if map.contains_key("done") {
            return self.counted(value);
        }
        if let Some(name) = map.get("pot").and_then(Value::as_str) {
            let pot = spaced(name);
            if map.get("locked").is_some_and(|on| *on == true) {
                return format!("{pot} is locked");
            }
            let what = value["resource"]
                .as_str()
                .map_or(String::new(), |id| format!(" {}", spaced(id)));
            return match value["of"] == "own" {
                true => format!("the player's own{what} in {pot}"),
                false => format!("the{what} in {pot}"),
            };
        }
        if let Some(name) = map.get("graded").and_then(Value::as_str) {
            return format!("{} is {}", spaced(name), listed(&map["is"]));
        }
        if map.contains_key("picked") {
            let does = map.get("do").and_then(Value::as_str).unwrap_or("count");
            let of = match map.get("of") {
                Some(of) => self.value(of),
                None => "its amount".into(),
            };
            let of = if does == "count" {
                String::new()
            } else {
                format!(" {of}")
            };
            return format!("the {does}{of} over {}", self.gave(value));
        }
        if map.contains_key("asked") {
            return format!("the number of {}", self.gave(value));
        }
        if let Some(what) = map.get("pieces") {
            let doc = &self.mechanics["procedures"];
            return crate::boards::words::count(doc, what, &|node| self.value(node));
        }
        for (key, join) in [("all", " and "), ("any", " or ")] {
            if let Some(parts) = map.get(key).and_then(Value::as_array) {
                return self.joined(parts, join);
            }
        }
        if let Some(inner) = map.get("not") {
            return format!("not {}", self.value(inner));
        }
        if let Some(fact) = map.get("fact").and_then(Value::as_str) {
            return format!("the fact {} is known", spaced(fact));
        }
        if let Some(guard) = map.get("journey") {
            let line = journeys::guard(&self.mechanics["procedures"], guard);
            return line.unwrap_or_else(|| "always".into());
        }
        if let Some(op) = map.get("calc").and_then(Value::as_str) {
            let parts = map.get("of").and_then(Value::as_array);
            let parts = parts.map_or(&[][..], Vec::as_slice);
            let line = match op {
                "add" => format!("({})", self.joined(parts, " + ")),
                "sub" => match parts {
                    [zero, taken] if zero == &json!({"lit": 0}) => {
                        format!("minus {}", self.value(taken))
                    }
                    _ => format!("({})", self.joined(parts, " \u{2212} ")),
                },
                "mul" => format!("({})", self.joined(parts, " \u{d7} ")),
                "div" => format!("({})", self.joined(parts, " \u{f7} ")),
                "half" => format!("half of {}", self.joined(parts, ", ")),
                "cap" => self.joined(parts, ", but no more than "),
                "min" => format!("the lowest of {}", self.joined(parts, ", ")),
                "max" => format!("the highest of {}", self.joined(parts, ", ")),
                "eq" => self.joined(parts, " is "),
                "gt" => self.joined(parts, " is more than "),
                "lt" => self.joined(parts, " is less than "),
                "gte" => self.joined(parts, " is at least "),
                "lte" => self.joined(parts, " is at most "),
                other => format!("{} of {}", spaced(other), self.joined(parts, ", ")),
            };
            return line + &rest(self, value, &["calc", "of"]);
        }
        listed(value)
    }

    fn joined(&self, parts: &[Value], join: &str) -> String {
        let words: Vec<String> = parts.iter().map(|part| self.value(part)).collect();
        words.join(join)
    }

    fn reading(&self, roll: &Value, from: &Value) -> String {
        self.read_words(&listed(roll), from)
    }

    fn read_words(&self, named: &str, from: &Value) -> String {
        let reading = from["reading"].as_str().unwrap_or("sum");
        let at = if empty(&from["at"]) {
            String::new()
        } else {
            format!(" at {}", self.value(&from["at"]))
        };
        format!("{}{at} of {named}", spaced(reading))
    }

    /// A name as its label. A setting shows the number it has now.
    fn reference(&self, name: &str) -> String {
        if name == crate::journeys::FOES_NEAR {
            return "the number of foes here".into();
        }
        let (kind, id) = name.split_once('.').unwrap_or(("", name));
        match kind {
            "value" => {
                let named = self.name("value", &json!(id));
                match self.now(id) {
                    Some(now) => format!("{named} ({now})"),
                    None => named,
                }
            }
            "resource" | "track" | "zone" | "card" => self.name(kind, &json!(id)),
            "aim" => format!("the target's {}", self.reference(id)),
            "input" => id.to_string(),
            _ => name.to_string(),
        }
    }

    fn now(&self, id: &str) -> Option<String> {
        let value = &self.mechanics[id];
        let value = if value.is_null() {
            let held = rows(&self.mechanics["procedures"], "values").find(|row| row["id"] == id)?;
            &held["initial"]
        } else {
            value
        };
        (!value.is_null()).then(|| listed(value))
    }

    fn card(&self, card: &Value) -> String {
        match card {
            Value::String(_) => self.name("card", card),
            Value::Object(map) if map.contains_key("id") => self.name("card", &card["id"]),
            Value::Null => "a card".into(),
            other => self.value(other),
        }
    }

    /// The label the document gives an id, or the id itself.
    fn name(&self, kind: &str, id: &Value) -> String {
        let Some(id) = id.as_str() else {
            return self.value(id);
        };
        let document = &self.mechanics["procedures"];
        rows(document, &format!("{kind}s"))
            .find(|row| row["id"] == id)
            .and_then(|row| row["label"].as_str())
            .filter(|label| !label.is_empty())
            .unwrap_or(id)
            .to_string()
    }
}

/// Each field that has no words of its own, with its value.
fn rest(words: &Words, value: &Value, said: &[&str]) -> String {
    let more: Vec<String> = value
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, item)| {
            // A type says how a value is stored, not what the rule does.
            key.as_str() != "type"
                && !said.contains(&key.as_str())
                && !DRESS.contains(&key.as_str())
                && !item.is_null()
        })
        .map(|(key, item)| {
            let shown = match item {
                Value::Object(map)
                    if !matches!(key.as_str(), "with" | "payload")
                        && ["lit", "ref", "read", "calc", "all", "any", "not", "fact"]
                            .iter()
                            .any(|key| map.contains_key(*key)) =>
                {
                    words.value(item)
                }
                Value::Object(map) => map
                    .iter()
                    .map(|(name, part)| format!("{} {}", spaced(name), words.value(part)))
                    .collect::<Vec<_>>()
                    .join(", "),
                other => listed(other),
            };
            format!("{} {shown}", spaced(key))
        })
        .collect();
    if more.is_empty() {
        String::new()
    } else {
        format!(" [{}]", more.join("; "))
    }
}

/// Whether a value answers yes or no.
fn judges(value: &Value) -> bool {
    matches!(
        value["calc"].as_str(),
        Some("eq" | "gt" | "lt" | "gte" | "lte")
    ) || ["all", "any", "not", "fact"]
        .iter()
        .any(|key| value.get(key).is_some())
}

/// Plain data in words.
fn listed(value: &Value) -> String {
    match value {
        Value::Null => "nothing".into(),
        Value::Bool(true) => "yes".into(),
        Value::Bool(false) => "no".into(),
        Value::String(text) if text.is_empty() => "nothing".into(),
        Value::String(text) => match serde_json::from_str::<Value>(text) {
            // A ruleset keeps its tables as text. The mark changes when a number in one does.
            Ok(Value::Object(table)) => {
                let mark = digest(&Value::Object(table.clone()));
                format!("a table of {} settings (mark {})", table.len(), &mark[..8])
            }
            _ => text.clone(),
        },
        Value::Number(number) => number.to_string(),
        Value::Array(items) if items.is_empty() => "none".into(),
        Value::Array(items) => items.iter().map(listed).collect::<Vec<_>>().join(", "),
        Value::Object(map) => map
            .iter()
            .filter(|(key, _)| !DRESS.contains(&key.as_str()))
            .map(|(key, item)| match item {
                Value::Object(_) => format!("{} ({})", spaced(key), listed(item)),
                item => format!("{} {}", spaced(key), listed(item)),
            })
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn spaced(text: &str) -> String {
    text.replace(['_', '-'], " ")
}

fn empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

fn rows<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value[key].as_array().into_iter().flatten()
}

/// The digest of a value whose keys are sorted, so key order never matters.
pub fn digest(value: &Value) -> String {
    let mut text = String::new();
    canonical(value, &mut text);
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn canonical(value: &Value, out: &mut String) {
    match value {
        Value::String(text) => quoted(text, out),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                canonical(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut rows: Vec<_> = map.iter().collect();
            rows.sort_by_key(|(key, _)| *key);
            out.push('{');
            for (index, (key, item)) in rows.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                quoted(key, out);
                out.push(':');
                canonical(item, out);
            }
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// JSON text in ASCII alone, as the stored digests were written.
fn quoted(text: &str, out: &mut String) {
    for ch in Value::from(text).to_string().chars() {
        if ch < '\u{7f}' {
            out.push(ch);
        } else {
            for unit in ch.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> Value {
        json!({
            "mechanics": {
                "target": 12,
                "unrelated": 3,
                "procedures": {
                    "version": 1, "revision": "1",
                    "resources": [
                        {"id": "light", "label": "Light", "min": 0, "max": 5, "initial": 3},
                        {"id": "gold", "label": "Gold", "min": 0, "max": 9, "initial": 1},
                    ],
                    "values": [{"id": "target", "label": "Target", "type": "number", "initial": 12}],
                    "ends": [{"id": "dark", "outcome": "defeat", "when": {"resource": "light", "at_min": true}}],
                    "procedures": [
                        {"id": "search", "label": "Search", "actor": "self", "player_action": true,
                         "cost": [{"resource": "light", "amount": 1}],
                         "available": {"calc": "gte", "of": [{"ref": "resource.light"}, {"lit": 1}]},
                         "steps": [
                            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20,
                             "mode": "sum", "against": {"ref": "value.target"}},
                            {"op": "branch",
                             "when": {"calc": "gte", "of": [{"read": "die", "reading": "margin"}, {"lit": 0}]},
                             "then": [{"op": "call", "procedure": "find", "max_depth": 4}],
                             "else": [{"op": "adjust", "resource": "light", "amount": {"lit": -1}}]},
                         ]},
                        {"id": "find", "label": "Find a clue", "steps": [
                            {"op": "emit", "event": "clue_found", "for": "narrative"}]},
                        {"id": "shop", "label": "Shop", "steps": [
                            {"op": "adjust", "resource": "gold", "amount": {"lit": -1}}]},
                    ],
                },
            },
            "kit": {"items": {"lamp": {"id": "lamp", "name": "Lamp", "light": 2, "art": "lamp.png"}}},
        })
    }

    fn journeys() -> Value {
        let mut rules = rules();
        rules["mechanics"]["procedures"]["tracks"] = json!([{"id": "doom", "label": "Doom", "min": 0, "max": 6, "owner": "shared"},
                   {"id": "calm", "label": "Calm", "min": 0, "max": 6, "owner": "shared"}]);
        rules["mechanics"]["procedures"]["journeys"] = json!({
            "version": 1,
            "topics": [{"id": "tide", "label": "Ask about the tide", "person": "mara",
                "needs": [{"is": "clock", "track": "doom", "at_least": 2}],
                "gives": [{"do": "clock", "track": "doom", "by": 1}]}],
            "alarms": [
                {"id": "bell", "label": "The bell", "track": "doom", "at": 4,
                 "gives": [{"do": "change", "resource": "light", "by": -1}], "resets": true},
                {"id": "hush", "label": "The hush", "track": "calm", "at": 4,
                 "gives": [{"do": "change", "resource": "gold", "by": -1}]}],
        });
        rules
    }

    #[test]
    fn requirement_23_a_travel_talk_or_clock_rule_is_read_and_goes_stale() {
        let lines = derived(&journeys());
        let line = |owner: &str| {
            let found = lines.iter().find(|line| line.owner == owner);
            found.expect(owner).words.clone()
        };
        assert_eq!(
            line("procedures.talk-tide"),
            "Ask about the tide: a player can start this; \
             only when mara is here and doom must reach 2; raises Doom by 1."
        );
        assert_eq!(
            line("journeys.alarms.bell"),
            "The bell: when Doom reaches 4; lowers Light by 1; then the clock starts again."
        );

        let own = "/mechanics/procedures/journeys/topics/0/gives/0/by";
        let bell = "/mechanics/procedures/journeys/alarms/0/gives/0/by";
        let hush = "/mechanics/procedures/journeys/alarms/1/gives/0/by";
        let changes = |owner: &str, pointer: &str| {
            let mut edited = journeys();
            *edited.pointer_mut(pointer).unwrap() = json!(-9);
            basis(&edited, owner) != basis(&journeys(), owner)
        };
        for pointer in [own, bell] {
            assert!(changes("procedures.talk-tide", pointer), "{pointer}");
        }
        assert!(changes("journeys.alarms.bell", bell));
        assert!(
            !changes("procedures.talk-tide", hush),
            "another clock's alarm"
        );
        assert!(
            !changes("procedures.shop", bell),
            "a rule that moves no clock"
        );
    }

    #[test]
    fn requirement_23_a_procedure_reads_as_a_sentence() {
        let rules = rules();
        let mechanics = &rules["mechanics"];
        let search = &mechanics["procedures"]["procedures"][0];
        assert_eq!(
            procedure("Search", search, mechanics),
            "Search: a player can start this; only when Light is at least 1; costs 1 Light; \
             rolls 1d20 against Target (12) as die; if the margin of die is at least 0 \
             (runs Find a clue [max depth 4]) otherwise (changes Light by -1)."
        );
        let mut bound = search.clone();
        bound["inputs"] =
            json!([{"name": "force", "type": "number", "source": {"ref": "resource.light"}}]);
        let words = procedure("Search", &bound, mechanics);
        assert!(words.contains("takes force from Light"), "{words}");
        assert_eq!(
            row("Lamp", &rules["kit"]["items"]["lamp"]),
            "Lamp: light 2."
        );
        assert_eq!(setting("target", &json!(4)), "target starts at 4.");
    }

    #[test]
    fn requirement_23_a_rule_rests_on_what_it_reads_and_nothing_else() {
        let before = basis(&rules(), "procedures.search");
        let changed = |pointer: &str, value: Value| {
            let mut rules = rules();
            *rules.pointer_mut(pointer).unwrap() = value;
            basis(&rules, "procedures.search") != before
        };
        let document = "/mechanics/procedures";
        for (pointer, value) in [
            ("/mechanics/target".to_string(), json!(13)),
            (format!("{document}/procedures/0/cost/0/amount"), json!(2)),
            (
                format!("{document}/procedures/1/steps/0/event"),
                json!("lost"),
            ),
            (format!("{document}/resources/0/max"), json!(4)),
            (format!("{document}/ends/0/outcome"), json!("victory")),
        ] {
            assert!(changed(&pointer, value), "{pointer} changes the rule");
        }
        for (pointer, value) in [
            ("/mechanics/unrelated".to_string(), json!(4)),
            (
                format!("{document}/procedures/2/steps/0/amount/lit"),
                json!(-2),
            ),
            (format!("{document}/resources/1/max"), json!(4)),
            (format!("{document}/procedures/0/label"), json!("Look")),
            (format!("{document}/revision"), json!("2")),
        ] {
            assert!(
                !changed(&pointer, value),
                "{pointer} is not part of the rule"
            );
        }
        assert_eq!(basis(&rules(), "procedures.gone"), Value::Null);
        assert_eq!(
            basis(&rules(), "kit.items.lamp"),
            json!({"id": "lamp", "name": "Lamp", "light": 2})
        );
    }

    /// Change each executable field of each step in turn. The sentence must change.
    #[test]
    fn requirement_23_no_field_changes_without_changing_the_words() {
        fn paths(value: &Value, at: String, out: &mut Vec<String>) {
            match value {
                Value::Object(map) => map
                    .iter()
                    .filter(|(key, _)| !DRESS.contains(&key.as_str()))
                    .for_each(|(key, item)| paths(item, format!("{at}/{key}"), out)),
                Value::Array(items) => items
                    .iter()
                    .enumerate()
                    .for_each(|(index, item)| paths(item, format!("{at}/{index}"), out)),
                Value::Null => {}
                _ => out.push(at),
            }
        }
        fn documents(value: &Value, out: &mut Vec<Value>) {
            match value {
                Value::Object(map) if value["procedures"].is_array() => {
                    out.push(Value::Object(map.clone()));
                }
                Value::Object(map) => map.values().for_each(|item| documents(item, out)),
                Value::Array(items) => items.iter().for_each(|item| documents(item, out)),
                _ => {}
            }
        }
        let mut written = Vec::new();
        for text in [
            include_str!("try_templates.json"),
            include_str!("../wave3/d20.json"),
            include_str!("../wave3/fifth.json"),
            include_str!("../wave3/ore.json"),
        ] {
            documents(&serde_json::from_str(text).unwrap(), &mut written);
        }
        let mut silent = Vec::new();
        let mut tried = 0;
        for document in written {
            let mechanics = json!({"procedures": document});
            for row in rows(&document, "procedures") {
                let said = procedure("Rule", row, &mechanics);
                let mut fields = Vec::new();
                paths(row, String::new(), &mut fields);
                // A type says how a value is stored. The check refuses one that does not fit.
                fields.retain(|field| field != "/id" && !field.ends_with("/type"));
                for field in &fields {
                    let step = field
                        .strip_suffix("/sides")
                        .and_then(|step| row.pointer(step));
                    if step.is_some_and(|step| step["count"] == json!({"lit": 0})) {
                        continue; // No die is rolled, so its sides do nothing.
                    }
                    let mut other = row.clone();
                    let slot = other.pointer_mut(field).unwrap();
                    *slot = match &*slot {
                        Value::Bool(on) => json!(!on),
                        Value::Number(_) => json!(987),
                        _ => json!("zzz"),
                    };
                    tried += 1;
                    if procedure("Rule", &other, &mechanics) == said {
                        silent.push(format!("{}{field}", row["id"]));
                    }
                }
            }
        }
        assert!(tried > 500, "{tried} fields");
        assert!(silent.is_empty(), "{silent:?}");
    }
}
