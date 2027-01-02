//! What every rule, value, item, card, place and control of a book reads,
//! changes, calls, unlocks and offers, and what a change to one of them reaches.
//!
//! The index is read from the definitions themselves. Each link keeps the exact
//! field that makes it, so a page can open that field. Nothing here plays a
//! rule, and nothing is decided by a label or a name.
//!
//! The book is the document `rule_words::basis` reads: `mechanics` with its
//! `procedures`, `character`, `characters`, `kit`, `world` and, for the controls,
//! `layout`. A rules file that keeps `rules` and `procedures` side by side reads
//! the same.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::rule_words::DRESS;
use crate::{journeys, procedure_diagnose};

/// How one definition uses another. The first named is the one that uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// Takes its number, cards or state while it resolves.
    Reads,
    /// Can only be done while this holds.
    Needs,
    Changes,
    /// Runs the other rule.
    Calls,
    /// Makes the other rule possible for someone.
    Unlocks,
    /// Becomes something a player can press.
    Offers,
    /// Puts it on a seat's screen.
    Shows,
}

/// One definition of the book.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Entry {
    pub key: String,
    /// The list it belongs to, such as `procedures`, `items` or `offers`.
    pub kind: String,
    pub id: String,
    pub title: String,
    /// JSON pointers into the book. An item has one in the kit and one in play.
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Link {
    pub from: String,
    pub to: String,
    pub how: How,
    /// A JSON pointer to the field that makes the link.
    pub path: String,
}

/// A field that names something the book does not have.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Missing {
    pub from: String,
    pub kind: String,
    pub id: String,
    pub path: String,
}

/// Something a change reaches.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reached {
    pub key: String,
    pub kind: String,
    pub title: String,
    /// Uses the changed thing itself.
    pub direct: bool,
    /// Differs only because a number or a pile an affected rule writes differs.
    pub in_play: bool,
    /// The links from the changed thing to this one, in order.
    pub route: Vec<Link>,
}

/// Something nothing in the book reads.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Unread {
    pub key: String,
    pub kind: String,
    pub title: String,
    pub path: String,
    /// Rules change it, and still nothing reads it.
    pub changed: bool,
    /// Players can see it on their screen.
    pub shown: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Break {
    /// The definition that stops working.
    pub key: String,
    pub title: String,
    /// The field to repair, in the changed book.
    pub path: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Impact {
    pub changed: Vec<String>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// Faults that the change brings. Faults the book already had are left out.
    pub breaks: Vec<Break>,
    /// Everything that may play differently, nearest first.
    pub reaches: Vec<Reached>,
}

#[derive(Clone, Debug, Default)]
pub struct Index {
    entries: BTreeMap<String, Entry>,
    links: BTreeSet<Link>,
    missing: Vec<Missing>,
    /// A second name for an entry, such as the kit row of an item in play.
    other_names: BTreeMap<String, String>,
    /// Each definition without its names and credits, to tell what changed.
    rows: BTreeMap<String, Vec<Value>>,
}

/// Every roll, which a bonus that names no rule raises.
const ROLLS: &str = "rolls.every";
const NESTED: &[&str] = &["steps", "then", "else", "body"];
/// Lists whose rows a step may name without declaring them first.
const LOOSE: &[&str] = &["conditions", "facts", "cards"];
/// Lists that hold something to read, so a row nobody reads may be a mistake.
const READABLE: &[&str] = &[
    "resources",
    "tracks",
    "values",
    "derived",
    "rules",
    "conditions",
    "zones",
    "dice",
    "instruments",
    "cards",
    "facts",
    "fields",
];
const JOURNEY_LISTS: &[&str] = &[
    "rewards", "topics", "doings", "attempts", "scenes", "climates", "statuses", "tokens",
    "alarms", "beats", "tables", "slots", "items", "spots", "injuries", "heirs", "bonds", "claims",
    "dues", "factions", "careers", "advances", "studies", "powers", "crafts",
];
const FIGHT_LISTS: &[&str] = &["attacks", "defences", "foes"];
const CARD_LISTS: &[&str] = &["draws", "plays", "markets", "commits", "passes", "triggers"];

/// What a book says of scoring, and the kind each list is known by.
const SCORING: [(&str, &str); 3] = [
    ("lines", "score_lines"),
    ("ties", "ties"),
    ("endings", "endings"),
];

fn rows<'a>(node: &'a Value, key: &str) -> impl Iterator<Item = (usize, &'a Value)> {
    node[key].as_array().into_iter().flatten().enumerate()
}

fn members<'a>(node: &'a Value, key: &str) -> impl Iterator<Item = (&'a String, &'a Value)> {
    node[key].as_object().into_iter().flatten()
}

fn named<'a>(node: &'a Value, key: &str) -> Option<&'a str> {
    node[key].as_str().filter(|text| !text.trim().is_empty())
}

/// One more part of a JSON pointer.
fn under(path: &str, part: impl std::fmt::Display) -> String {
    let part = part.to_string().replace('~', "~0").replace('/', "~1");
    format!("{path}/{part}")
}

/// A definition without its names and credits. An input's `source` says which
/// number it reads, so that one stays, and only a credit goes.
fn plain(value: &Value) -> Value {
    let Value::Object(map) = value else {
        return match value {
            Value::Array(rows) => rows.iter().map(plain).collect(),
            other => other.clone(),
        };
    };
    let kept = map.iter().filter(|(key, value)| {
        let dress = DRESS.contains(&key.as_str()) && !(*key == "source" && value.is_object());
        !dress && !value.is_null()
    });
    Value::Object(
        kept.map(|(key, value)| (key.clone(), plain(value)))
            .collect(),
    )
}

/// Whether a roll is raised by a bonus that names no rule, anywhere below.
fn raises_every_roll(node: &Value) -> bool {
    match node {
        Value::Object(map) => {
            rows(node, "bonuses").any(|(_, bonus)| named(bonus, "to").is_none())
                || map.values().any(raises_every_roll)
        }
        Value::Array(list) => list.iter().any(raises_every_roll),
        _ => false,
    }
}

fn parts(pointer: &str) -> Vec<String> {
    let parts = pointer.split('/').skip(1);
    parts
        .map(|part| part.replace("~1", "/").replace("~0", "~"))
        .collect()
}

/// Where a book keeps its settings and its procedure document.
struct Homes {
    settings: &'static str,
    document: &'static str,
}

fn homes(book: &Value) -> Homes {
    if book["mechanics"].is_object() {
        Homes {
            settings: "/mechanics",
            document: "/mechanics/procedures",
        }
    } else {
        Homes {
            settings: "/rules",
            document: "/procedures",
        }
    }
}

/// The document a table would open, with what it takes from the world and kit.
fn whole(book: &Value) -> Result<Value, String> {
    let empty = json!({});
    let document = book.pointer(homes(book).document).unwrap_or(&empty);
    let kit = json!({"items": book["kit"]["items"], "enemies": book["kit"]["enemies"]});
    journeys::gather(document, &book["world"], &kit)
}

/// The document as a table opens it: with its places, and with each value at
/// the setting of the same name.
pub(crate) fn playable(book: &Value) -> Result<Value, String> {
    let mut document = whole(book)?;
    let settings = book.pointer(homes(book).settings).unwrap_or(&Value::Null);
    for row in document["values"].as_array_mut().into_iter().flatten() {
        let set = row["id"].as_str().and_then(|id| settings[id].as_i64());
        if let Some(number) = set {
            row["initial"] = json!(number);
        }
    }
    Ok(document)
}

impl Index {
    pub fn of(book: &Value) -> Self {
        let mut read = Reader {
            index: Index::default(),
            named_sources: false,
        };
        let homes = homes(book);
        let empty = Value::Null;
        let settings = book.pointer(homes.settings).unwrap_or(&empty);
        let document = book.pointer(homes.document).unwrap_or(&empty);
        read.named_sources = crate::input_sources::explicit(document);
        read.collect(book, settings, document, &homes);
        read.link(book, settings, document, &homes);
        read.offers(book, document);
        read.screens(book, document);
        read.index
    }

    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }

    pub fn links(&self) -> impl Iterator<Item = &Link> {
        self.links.iter()
    }

    pub fn missing(&self) -> &[Missing] {
        &self.missing
    }

    /// The entry a key names, also by its other name.
    pub fn entry(&self, key: &str) -> Option<&Entry> {
        let key = self.other_names.get(key).map_or(key, String::as_str);
        self.entries.get(key)
    }

    /// Everything that decides how a rule plays out, as the book has it now: what
    /// it reads, needs, runs and changes, what answers those changes, and what
    /// raises its rolls. Without a rule it is the whole book.
    pub(crate) fn behind(&self, key: &str) -> BTreeMap<&str, &[Value]> {
        // These act on their own once a number, a clock or a pile changes.
        let answers = ["alarms", "beats", "events", "ends", "triggers", "defeat"];
        let apart = ["cases", "controls", "offers", "book"];
        let kind = |key: &str| {
            self.entries
                .get(key)
                .map_or("", |entry| entry.kind.as_str())
        };
        let mut found: BTreeSet<&str> = BTreeSet::new();
        let mut queue: Vec<&str> = match self.entry(key) {
            Some(entry) => vec![&entry.key],
            None => self.entries.keys().map(String::as_str).collect(),
        };
        while let Some(at) = queue.pop() {
            if apart.contains(&kind(at)) || !found.insert(at) {
                continue;
            }
            for link in &self.links {
                if link.from == at && link.how != How::Unlocks {
                    queue.push(&link.to);
                }
                if link.to == at
                    && match link.how {
                        How::Changes => self.is_rule(at),
                        How::Unlocks => true,
                        _ => answers.contains(&kind(&link.from)),
                    }
                {
                    queue.push(&link.from);
                }
            }
        }
        let rows = |key| Some((key, self.rows.get(key)?.as_slice()));
        found.into_iter().filter_map(rows).collect()
    }

    /// The definition that holds a field.
    pub fn at(&self, pointer: &str) -> Option<&Entry> {
        let holds = |path: &str| {
            pointer
                .strip_prefix(path)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        self.entries
            .values()
            .filter(|entry| entry.kind != "offers")
            .flat_map(|entry| entry.paths.iter().map(move |path| (path, entry)))
            .filter(|(path, _)| holds(path))
            .max_by_key(|(path, _)| path.len())
            .map(|(_, entry)| entry)
    }

    /// What one definition reads, changes, calls, unlocks and offers, and what
    /// uses it in turn.
    pub fn about(&self, key: &str) -> Value {
        let Some(entry) = self.entry(key) else {
            return Value::Null;
        };
        let row = |other: &str, link: &Link| {
            let title = self.entries.get(other).map_or(other, |entry| &entry.title);
            json!({"key": other, "title": title, "how": link.how, "path": link.path})
        };
        let uses = |how: How| -> Vec<Value> {
            let own = self.links.iter().filter(|link| link.from == entry.key);
            own.filter(|link| link.how == how)
                .map(|link| row(&link.to, link))
                .collect()
        };
        let used_by: Vec<Value> = (self.links.iter())
            .filter(|link| link.to == entry.key)
            .map(|link| row(&link.from, link))
            .collect();
        let readers: Vec<Reached> = (self.reach(std::slice::from_ref(&entry.key)).into_iter())
            .filter(|row| !row.direct)
            .collect();
        json!({
            "entry": entry,
            "reads": uses(How::Reads), "needs": uses(How::Needs),
            "changes": uses(How::Changes), "calls": uses(How::Calls),
            "unlocks": self.unlocked_by(&entry.key), "offers": uses(How::Offers),
            "shows": uses(How::Shows),
            "used_by": used_by, "indirectly_used_by": readers,
        })
    }

    /// What this makes possible: directly, or by changing what something needs.
    fn unlocked_by(&self, key: &str) -> Vec<Value> {
        let title = |key: &str| self.entries.get(key).map_or("", |entry| &entry.title);
        let mut out = Vec::new();
        for link in self.links.iter().filter(|link| link.from == key) {
            if link.how == How::Unlocks {
                out.push(json!({"key": link.to, "title": title(&link.to), "path": link.path}));
            }
            if link.how != How::Changes {
                continue;
            }
            for next in self.links.iter() {
                if next.to == link.to && next.how == How::Needs && next.from != key {
                    out.push(json!({"key": next.from, "title": title(&next.from),
                        "through": link.to, "path": link.path}));
                }
            }
        }
        for next in self.links.iter() {
            if next.to == key && next.how == How::Needs {
                out.push(json!({"key": next.from, "title": title(&next.from), "path": next.path}));
            }
        }
        out.dedup();
        out
    }

    /// Everything that may play differently when the named definitions change,
    /// nearest first. What only differs through a number, a pile or a state that
    /// an affected rule writes comes after what the definitions themselves reach.
    pub fn reach(&self, changed: &[String]) -> Vec<Reached> {
        let mut uses: BTreeMap<&str, Vec<&Link>> = BTreeMap::new();
        let mut used: BTreeMap<&str, Vec<&Link>> = BTreeMap::new();
        for link in &self.links {
            uses.entry(&link.from).or_default().push(link);
            used.entry(&link.to).or_default().push(link);
        }
        let none = Vec::new();
        let roots: BTreeSet<&str> = (changed.iter())
            .filter_map(|key| self.entry(key))
            .map(|entry| entry.key.as_str())
            .collect();
        // How each thing was first reached: the thing before it, and the link.
        let mut came: BTreeMap<&str, (&str, &Link)> = BTreeMap::new();
        let mut order: Vec<(&str, bool)> = Vec::new();
        // What plays differently itself. An item whose action changed does not
        // change its other actions, and neither does a rule that only writes a
        // changed number, unless they are reached another way too.
        let mut differs = roots.clone();
        let mut queue: VecDeque<&str> = roots.iter().copied().collect();
        while let Some(at) = queue.pop_front() {
            let (root, whole) = (roots.contains(at), differs.contains(at));
            let back = used.get(at).unwrap_or(&none).iter();
            let back = back
                .filter(|link| link.how != How::Offers && (root || link.how != How::Changes))
                .map(|link| {
                    let holds = matches!(link.how, How::Unlocks | How::Shows | How::Changes);
                    (link.from.as_str(), *link, !holds)
                });
            let on = uses.get(at).unwrap_or(&none).iter();
            let on = on
                .filter(|link| match link.how {
                    How::Offers => true,
                    How::Unlocks => whole,
                    // A bonus changes the rule it names, not a number that rule keeps.
                    How::Changes => whole && self.is_rule(&link.to),
                    _ => false,
                })
                .map(|link| (link.to.as_str(), *link, true));
            for (next, link, itself) in back.chain(on) {
                if roots.contains(next) {
                    continue;
                }
                let fresh = !came.contains_key(next);
                if fresh {
                    came.insert(next, (at, link));
                    order.push((next, false));
                }
                if (itself && differs.insert(next)) || fresh {
                    queue.push_back(next);
                }
            }
        }
        // What the affected rules write, and who reads that.
        let mut played: BTreeSet<&str> = BTreeSet::new();
        let mut queue: VecDeque<&str> = differs.iter().copied().collect();
        while let Some(at) = queue.pop_front() {
            let on = uses.get(at).unwrap_or(&none).iter();
            let on = on
                .filter(|link| matches!(link.how, How::Changes | How::Unlocks | How::Offers))
                .map(|link| (link.to.as_str(), *link));
            // The readers of what differs by itself were all found above.
            let back = used.get(at).unwrap_or(&none).iter();
            let back = back
                .filter(|link| {
                    played.contains(at)
                        && matches!(link.how, How::Reads | How::Needs | How::Calls | How::Shows)
                })
                .map(|link| (link.from.as_str(), *link));
            let found: Vec<(&str, &Link)> = on.chain(back).collect();
            for (next, link) in found {
                if !differs.insert(next) {
                    continue;
                }
                played.insert(next);
                queue.push_back(next);
                if !came.contains_key(next) {
                    came.insert(next, (at, link));
                    order.push((next, true));
                }
            }
        }
        let found = order.into_iter().map(|(key, in_play)| {
            let mut route = Vec::new();
            let mut at = key;
            while let Some((before, link)) = came.get(at) {
                route.push((*link).clone());
                at = before;
            }
            route.reverse();
            let entry = &self.entries[key];
            Reached {
                key: entry.key.clone(),
                kind: entry.kind.clone(),
                title: entry.title.clone(),
                direct: route.len() == 1 && !in_play,
                in_play,
                route,
            }
        });
        let mut found: Vec<Reached> = found.collect();
        found.sort_by_key(|row| (row.in_play, row.route.len()));
        found
    }

    fn is_rule(&self, key: &str) -> bool {
        key == ROLLS
            || (self.entries.get(key)).is_some_and(|entry| {
                matches!(
                    entry.kind.as_str(),
                    "procedures" | "offers" | "attacks" | "rolls"
                )
            })
    }

    /// Definitions that hold something to read and that nothing in the book reads.
    pub fn unread(&self) -> Vec<Unread> {
        let uses = |key: &str, which: &[How]| {
            (self.links.iter())
                .any(|link| link.to == key && link.from != key && which.contains(&link.how))
        };
        (self.entries.values())
            .filter(|entry| READABLE.contains(&entry.kind.as_str()) && !entry.paths.is_empty())
            .filter(|entry| !uses(&entry.key, &[How::Reads, How::Needs, How::Calls]))
            .map(|entry| Unread {
                key: entry.key.clone(),
                kind: entry.kind.clone(),
                title: entry.title.clone(),
                path: entry.paths[0].clone(),
                changed: uses(&entry.key, &[How::Changes, How::Unlocks]),
                shown: uses(&entry.key, &[How::Shows]),
            })
            .collect()
    }
}

/// The book with one field set, or one definition taken out. `book` stays as it
/// is, so a page can ask what an edit would do before it makes it.
///
/// `{"set": "/mechanics/target", "value": 15}` or `{"remove": "kit.items.lamp"}`.
pub fn propose(book: &Value, edit: &Value) -> Result<Value, String> {
    let mut out = book.clone();
    if let Some(pointer) = edit["set"].as_str() {
        let (home, field) = pointer.rsplit_once('/').ok_or("Name the field to change")?;
        let field = parts(&format!("/{field}")).remove(0);
        let value = edit.get("value").ok_or("Say what the field becomes")?;
        match out.pointer_mut(home) {
            Some(Value::Object(map)) => {
                map.insert(field, value.clone());
            }
            Some(Value::Array(list)) => {
                let slot = field.parse().ok().and_then(|at: usize| list.get_mut(at));
                *slot.ok_or("That field is no longer there")? = value.clone();
            }
            _ => return Err("That field is no longer there".into()),
        }
        return Ok(out);
    }
    let key = edit["remove"].as_str().ok_or("Set a field, or remove")?;
    let index = Index::of(book);
    let entry = (index.entry(key))
        .filter(|entry| entry.kind != "offers" && !entry.paths.is_empty())
        .ok_or("Nothing in this book has that name")?;
    if entry.kind == "cards_setup" {
        // Its place in the book holds the actions of the piles too.
        return Err("Change how the piles open one field at a time".into());
    }
    for pointer in &entry.paths {
        let (home, field) = pointer.rsplit_once('/').unwrap_or(("", pointer));
        let field = parts(&format!("/{field}")).remove(0);
        match out.pointer_mut(home) {
            Some(Value::Object(map)) => {
                map.remove(&field);
            }
            Some(Value::Array(list)) => {
                if let Some(at) = field.parse().ok().filter(|at: &usize| *at < list.len()) {
                    list.remove(at);
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// What a change breaks, what it changes, and where to go.
pub fn impact(before: &Value, after: &Value) -> Impact {
    let (old, new) = (Index::of(before), Index::of(after));
    let mut out = Impact::default();
    for (key, rows) in &old.rows {
        match new.rows.get(key) {
            None => out.removed.push(key.clone()),
            Some(now) if now != rows => out.changed.push(key.clone()),
            _ => {}
        }
    }
    let fresh = new.rows.keys().filter(|key| !old.rows.contains_key(*key));
    out.added = fresh.cloned().collect();

    // A reader that the change adds counts as much as one that was there.
    let mut both = old.clone();
    both.entries.extend(new.entries.clone());
    both.links.extend(new.links.iter().cloned());
    let touched = [&out.changed[..], &out.removed, &out.added].concat();
    out.reaches = both.reach(&touched);

    let mut had: BTreeMap<(String, String), usize> = BTreeMap::new();
    for fault in faults(before, &old) {
        *had.entry((fault.key, fault.message)).or_default() += 1;
    }
    for fault in faults(after, &new) {
        let known = had
            .get_mut(&(fault.key.clone(), fault.message.clone()))
            .filter(|left| **left > 0);
        match known {
            Some(left) => *left -= 1,
            None => out.breaks.push(fault),
        }
    }
    out
}

/// Every fault of a book, at the definition and the field that has it.
fn faults(book: &Value, index: &Index) -> Vec<Break> {
    let homes = homes(book);
    let document = match whole(book) {
        Ok(document) => document,
        Err(message) => {
            return vec![Break {
                key: String::new(),
                title: String::new(),
                path: format!("{}/journeys", homes.document),
                message,
            }];
        }
    };
    let make = |path: String, message: String| {
        let entry = index.at(&path);
        Break {
            key: entry.map(|entry| entry.key.clone()).unwrap_or_default(),
            title: entry.map(|entry| entry.title.clone()).unwrap_or_default(),
            path,
            message,
        }
    };
    // A blank book is not a broken one.
    let diagnosed = if document["procedures"].is_array() {
        procedure_diagnose::diagnose(&document)
    } else {
        Vec::new()
    };
    let mut out: Vec<Break> = diagnosed
        .into_iter()
        .map(|fault| {
            let path = pointer_to(&document, &fault.path);
            make(format!("{}{path}", homes.document), fault.message)
        })
        .collect();
    for gone in &index.missing {
        // The checker points at the field or at what holds it.
        let holder = gone.path.rsplit_once('/').map_or("", |(holder, _)| holder);
        let told = |fault: &Break| fault.path == gone.path || fault.path == holder;
        if out
            .iter()
            .any(|fault| fault.key == gone.from && told(fault))
        {
            continue;
        }
        out.push(make(
            gone.path.clone(),
            format!("{} is named here, and the book no longer has it.", gone.id),
        ));
    }
    out
}

/// The pointer of a checker's path, such as `procedures.search.steps.0.count`.
/// It goes as deep as the document does.
fn pointer_to(document: &Value, path: &str) -> String {
    let names: Vec<&str> = path.split('.').collect();
    let mut out = String::new();
    let mut at = document;
    let mut from = 0;
    while from < names.len() {
        // An id may hold a dot itself, so the longest name that fits wins.
        let found = (from + 1..=names.len()).rev().find_map(|to| {
            let name = names[from..to].join(".");
            let (part, next) = match at {
                Value::Object(map) => (name.clone(), map.get(&name)?),
                Value::Array(list) => {
                    let by_id = |row: &Value| {
                        row["id"] == name.as_str()
                            || row["name"] == name.as_str()
                            || row == name.as_str()
                    };
                    let slot = (list.iter().position(by_id)).or_else(|| name.parse().ok())?;
                    (slot.to_string(), list.get(slot)?)
                }
                _ => return None,
            };
            Some((to, part, next))
        });
        let Some((to, part, next)) = found else {
            break;
        };
        // `procedures` alone names the list, not one of its rows.
        out = under(&out, part);
        at = next;
        from = to;
    }
    out
}

struct Reader {
    index: Index,
    /// The book names the source of each input, so a shared name means nothing.
    named_sources: bool,
}

impl Reader {
    // ------------------------------------------------------------ definitions

    fn entry(&mut self, list: &str, id: &str, title: &str, path: String, row: &Value) {
        let home = if JOURNEY_LISTS.contains(&list)
            || FIGHT_LISTS.contains(&list)
            || CARD_LISTS.contains(&list)
        {
            "journeys."
        } else {
            ""
        };
        self.entry_as(format!("{home}{list}.{id}"), list, id, title, path, row);
    }

    fn entry_as(
        &mut self,
        key: String,
        kind: &str,
        id: &str,
        title: &str,
        path: String,
        row: &Value,
    ) {
        let kept = self.index.rows.entry(key.clone()).or_default();
        kept.push(plain(row));
        let entry = self
            .index
            .entries
            .entry(key.clone())
            .or_insert_with(|| Entry {
                key,
                kind: kind.into(),
                id: id.into(),
                title: String::new(),
                paths: Vec::new(),
            });
        entry.paths.push(path);
        if entry.title.is_empty() || entry.title == entry.id {
            entry.title = if title.trim().is_empty() { id } else { title }.into();
        }
    }

    /// A row that describes the same thing as `main`, kept on another page.
    fn same_as(&mut self, main: &str, other: String, title: &str, path: String, row: &Value) {
        let (kind, id) = (self.index.entries.get(main))
            .map(|entry| (entry.kind.clone(), entry.id.clone()))
            .unwrap_or_default();
        self.entry_as(main.into(), &kind, &id, title, path, row);
        self.index.other_names.insert(other, main.into());
    }

    fn collect(&mut self, book: &Value, settings: &Value, document: &Value, homes: &Homes) {
        for (key, value) in settings.as_object().into_iter().flatten() {
            if key != "procedures" {
                self.entry("rules", key, key, under(homes.settings, key), value);
            }
        }
        let doc = homes.document;
        for list in [
            "resources",
            "tracks",
            "values",
            "derived",
            "modifiers",
            "pots",
            "conditions",
            "zones",
            "dice",
            "instruments",
            "blows",
            "cards",
            "tokens",
            "tricks",
            "groups",
            "climbs",
            "layouts",
            "columns",
            "lists",
            "in_play",
            "offers",
            "facts",
            "procedures",
            "ends",
            "events",
        ] {
            for (at, row) in rows(document, list) {
                let place = at.to_string();
                let id = row.as_str().or(named(row, "id")).unwrap_or(&place);
                let title = named(row, "label").unwrap_or(id);
                // The book's own tokens are drawn from a bag. Those of play are held.
                let list = if list == "tokens" { "bag_tokens" } else { list };
                let path = under(&under(doc, list.trim_start_matches("bag_")), at);
                self.entry(list, id, title, path, row);
            }
        }
        for (list, kind) in SCORING {
            for (at, row) in rows(&document["scoring"], list) {
                let place = at.to_string();
                let id = named(row, "id").unwrap_or(&place);
                let title = named(row, "label").unwrap_or(id);
                let path = under(&under(&under(doc, "scoring"), list), at);
                self.entry(kind, id, title, path, row);
            }
        }
        for (at, row) in rows(&document["turns"], "phases") {
            let id = named(row, "id").unwrap_or("");
            let title = named(row, "label").unwrap_or(id);
            let path = under(&under(&under(doc, "turns"), "phases"), at);
            self.entry("phases", id, title, path, row);
        }
        for (at, row) in rows(document, "boards") {
            let id = named(row, "id").unwrap_or("");
            let title = named(row, "name").unwrap_or(id);
            self.entry("boards", id, title, under(&under(doc, "boards"), at), row);
        }
        for list in ["pool", "pools"] {
            for (id, row) in members(document, list) {
                self.entry(list, id, id, under(&under(doc, list), id), row);
            }
        }
        let play = &document["journeys"];
        let at = under(doc, "journeys");
        for (home, lists) in [
            ("", JOURNEY_LISTS),
            ("fight", FIGHT_LISTS),
            ("cards", CARD_LISTS),
        ] {
            let (node, base) = if home.is_empty() {
                (play, at.clone())
            } else {
                (&play[home], under(&at, home))
            };
            for list in lists {
                for (slot, row) in rows(node, list) {
                    let id = named(row, "id").unwrap_or("").to_string();
                    let title = named(row, "label").unwrap_or(&id).to_string();
                    let path = under(&under(&base, list), slot);
                    self.entry(list, &id, &title, path, row);
                }
            }
        }
        // A status takes its name from the list of conditions.
        for (_, row) in rows(play, "statuses") {
            let id = named(row, "id").unwrap_or("");
            let other = format!("conditions.{id}");
            let Some(named) = self.index.entries.remove(&other) else {
                let key = format!("journeys.statuses.{id}");
                self.index.other_names.insert(other, key);
                continue;
            };
            let mut own = self.index.rows.remove(&other).unwrap_or_default();
            let key = format!("journeys.statuses.{id}");
            if let Some(entry) = self.index.entries.get_mut(&key) {
                entry.title = named.title;
                entry.paths.extend(named.paths);
            }
            self.index
                .rows
                .entry(key.clone())
                .or_default()
                .append(&mut own);
            self.index.other_names.insert(other, key);
        }
        for (list, home) in [
            ("defeat", &play["fight"]["defeat"]),
            ("travel", &play["travel"]),
            ("body", &play["body"]),
        ] {
            if home.is_object() {
                let path = if list == "defeat" {
                    under(&under(&at, "fight"), list)
                } else {
                    under(&at, list)
                };
                let title = match list {
                    "defeat" => "Defeat",
                    "body" => "Dying",
                    _ => "Travel",
                };
                self.entry_as(format!("journeys.{list}"), list, list, title, path, home);
            }
        }
        if let Some(cards) = play["cards"].as_object() {
            let opening: Map<String, Value> = (cards.iter())
                .filter(|(key, _)| !CARD_LISTS.contains(&key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            let path = under(&at, "cards");
            let row = Value::Object(opening);
            let title = "How the piles open";
            self.entry_as(
                "journeys.cards".into(),
                "cards_setup",
                "cards",
                title,
                path,
                &row,
            );
        }
        for home in ["kit", "world"] {
            for (table, list) in members(book, home) {
                for (id, row) in list.as_object().into_iter().flatten() {
                    if !row.is_object() {
                        continue;
                    }
                    let title = named(row, "name").or(named(row, "label")).unwrap_or(id);
                    let path = under(&under(&format!("/{home}"), table), id);
                    let own = format!("{home}.{table}.{id}");
                    let main = match (home, table.as_str()) {
                        ("kit", "items") => format!("journeys.items.{id}"),
                        ("kit", "enemies") => format!("journeys.foes.{id}"),
                        ("kit", "cards") => format!("cards.{id}"),
                        ("world", "climates") => format!("journeys.climates.{id}"),
                        _ => String::new(),
                    };
                    if self.index.entries.contains_key(&main) {
                        self.same_as(&main, own, title, path, row);
                    } else {
                        self.entry_as(own, table, id, title, path, row);
                    }
                }
            }
        }
        for (at, row) in rows(book, "characters") {
            let id = named(row, "id").unwrap_or("");
            let title = named(row, "name").unwrap_or(id);
            self.entry("characters", id, title, under("/characters", at), row);
        }
        for (at, row) in rows(book, "cases") {
            let id = named(row, "id").unwrap_or("");
            let title = named(row, "label").unwrap_or(id);
            let mut row = row.clone();
            if let Some(row) = row.as_object_mut() {
                // A result is not part of what the case asks.
                row.remove("last");
            }
            self.entry("cases", id, title, under("/cases", at), &row);
        }
        for list in ["fields", "tracks"] {
            for (at, row) in rows(&book["character"], list) {
                let id = named(row, "id").unwrap_or("");
                let title = named(row, "label").unwrap_or(id);
                let path = under(&under("/character", list), at);
                let key = format!("character.{list}.{id}");
                self.entry_as(key, "fields", id, title, path, row);
            }
        }
    }

    // ------------------------------------------------------------------ links

    fn add(&mut self, from: &str, how: How, to: String, path: &str) {
        if from != to {
            self.index.links.insert(Link {
                from: from.into(),
                to,
                how,
                path: path.into(),
            });
        }
    }

    /// Link to a row of one of these lists, the first that has it.
    fn to(&mut self, from: &str, how: How, lists: &[&str], id: &str, path: &str) {
        if id.trim().is_empty() {
            return;
        }
        let found = lists.iter().find_map(|list| {
            ["", "journeys.", "kit.", "world."].iter().find_map(|home| {
                let key = format!("{home}{list}.{id}");
                self.index.entry(&key).map(|entry| entry.key.clone())
            })
        });
        if let Some(key) = found {
            return self.add(from, how, key, path);
        }
        let list = lists[0];
        if LOOSE.contains(&list) {
            // A step may name this without a row of its own. It still links the
            // rules that share it.
            let key = format!("{list}.{id}");
            self.index.entries.insert(
                key.clone(),
                Entry {
                    key: key.clone(),
                    kind: list.into(),
                    id: id.into(),
                    title: id.into(),
                    paths: Vec::new(),
                },
            );
            return self.add(from, how, key, path);
        }
        self.index.missing.push(Missing {
            from: from.into(),
            kind: list.into(),
            id: id.into(),
            path: path.into(),
        });
    }

    /// Link the row a field of `node` names.
    fn field(&mut self, from: &str, how: How, lists: &[&str], node: &Value, key: &str, path: &str) {
        if let Some(id) = named(node, key) {
            self.to(from, how, lists, id, &under(path, key));
        }
    }

    /// A number that is paid: it goes down, and too little of it refuses the rule.
    fn spend(&mut self, from: &str, node: &Value, key: &str, path: &str) {
        self.field(from, How::Needs, &["resources"], node, key, path);
        self.field(from, How::Changes, &["resources"], node, key, path);
    }

    /// `resource.light`, `aim.zone.hand` and the other names an expression reads.
    fn name(&mut self, from: &str, how: How, name: &str, path: &str) {
        let name = name.strip_prefix("aim.").unwrap_or(name);
        let Some((kind, id)) = name.split_once('.') else {
            return;
        };
        match kind {
            "resource" => self.to(from, how, &["resources"], id, path),
            "track" => self.to(from, how, &["tracks"], id, path),
            "value" => self.to(from, how, &["values", "rules"], id, path),
            "derived" => self.to(from, how, &["derived"], id, path),
            "condition" => self.to(from, how, &["conditions"], id, path),
            "zone" => self.to(from, how, &["zones"], id, path),
            "card" => self.to(from, how, &["cards"], id, path),
            "regions" => self.to(from, how, &["boards"], id, path),
            _ => {}
        }
    }

    /// Everything a value, a condition or a comparison reads.
    fn expression(&mut self, from: &str, how: How, node: &Value, path: &str) {
        match node {
            Value::Array(items) => {
                for (at, item) in items.iter().enumerate() {
                    self.expression(from, how, item, &under(path, at));
                }
            }
            Value::Object(map) => {
                self.field(from, how, &["pots"], node, "pot", path);
                let done = under(path, "done");
                for (at, id) in rows(node, "done") {
                    let id = id.as_str().unwrap_or("");
                    self.to(from, how, &["procedures"], id, &under(&done, at));
                }
                let since = under(path, "since");
                let since = (&node["since"], &since);
                self.field(from, how, &["procedures"], since.0, "played", since.1);
                if map.contains_key("pot") || map.contains_key("amount") {
                    // A price, or what a pot holds of one thing.
                    self.field(from, how, &["resources"], node, "resource", path);
                }
                if let Some(name) = named(node, "item") {
                    self.name(from, how, name, &under(path, "item"));
                }
                if let Some(name) = named(node, "ref") {
                    self.name(from, how, name, &under(path, "ref"));
                } else if map.contains_key("lit") && !map.contains_key("calc") {
                    return;
                }
                self.field(from, how, &["facts"], node, "fact", path);
                let at = under(path, "pieces");
                self.field(from, how, &["boards"], &node["pieces"], "board", &at);
                let below = &node["below"];
                self.field(
                    from,
                    how,
                    &["tracks"],
                    below,
                    "track",
                    &under(path, "below"),
                );
                for (key, value) in map {
                    if value.is_object() || value.is_array() {
                        self.expression(from, how, value, &under(path, key));
                    }
                }
            }
            _ => {}
        }
    }

    /// A card named outright, or an expression that finds one.
    fn card(&mut self, from: &str, how: How, step: &Value, key: &str, path: &str) {
        let node = &step[key];
        let at = under(path, key);
        match node.as_str().or(node["lit"].as_str()) {
            Some(id) => self.to(from, how, &["cards"], id, &at),
            None => self.expression(from, how, node, &at),
        }
    }

    /// A pile that a question picks from, when it is one.
    fn pile(&mut self, from: &str, name: &str, path: &str) {
        if name.starts_with("zone.") {
            self.name(from, How::Reads, name, path);
        }
    }

    fn steps(&mut self, from: &str, list: &Value, path: &str) {
        for (at, step) in list.as_array().into_iter().flatten().enumerate() {
            self.step(from, step, &under(path, at));
        }
    }

    fn step(&mut self, from: &str, step: &Value, path: &str) {
        use How::{Calls, Changes, Needs, Reads, Unlocks};
        const RES: &[&str] = &["resources"];
        const ZONES: &[&str] = &["zones"];
        // The fields that name a row outright. The rest are expressions.
        let mut told: Vec<&str> = vec!["op", "as", "name", "payload", "options"];
        let mut link = |reader: &mut Self, key: &'static str, how: How, lists: &[&str]| {
            told.push(key);
            reader.field(from, how, lists, step, key, path);
        };
        match step["op"].as_str().unwrap_or("") {
            "roll" => {
                // A few older rolls name a way of rolling here, not an instrument.
                let declared = named(step, "instrument")
                    .is_some_and(|id| self.index.entry(&format!("instruments.{id}")).is_some());
                if declared {
                    link(self, "instrument", Reads, &["instruments"]);
                }
                if self.index.entries.contains_key(ROLLS) {
                    self.add(from, Reads, ROLLS.into(), path);
                }
            }
            "adjust" => {
                link(self, "resource", Changes, RES);
                link(self, "track", Changes, &["tracks"]);
            }
            "advance" => link(self, "track", Changes, &["tracks"]),
            "pot" => {
                link(self, "pot", Changes, &["pots"]);
                link(self, "resource", Changes, RES);
            }
            "condition" => {
                let key = if step["id"].is_string() { "id" } else { "as" };
                self.field(from, Changes, &["conditions"], step, key, path);
            }
            "call" | "wait" => link(self, "procedure", Calls, &["procedures"]),
            "send" => {
                link(self, "from", Changes, ZONES);
                link(self, "to", Changes, ZONES);
                if !step["reshuffle_from"].is_null() {
                    link(self, "reshuffle_from", Changes, ZONES);
                }
                self.card(from, Reads, step, "beside", path);
            }
            "attach" => {
                link(self, "from", Changes, ZONES);
                link(self, "to", Changes, ZONES);
            }
            "climb" => link(self, "of", Changes, &["climbs"]),
            "lay" => {
                link(self, "of", Changes, &["layouts"]);
                self.card(from, Reads, step, "onto", path);
            }
            "shift" => self.card(from, Reads, step, "card", path),
            "draft" => {
                for key in ["from", "to", "left"] {
                    if !step[key].is_null() {
                        link(self, key, Changes, ZONES);
                    }
                }
            }
            "select" => {
                let at = under(path, "from");
                if let Some(pile) = step["from"].as_str() {
                    self.pile(from, pile, &at);
                }
                for (n, pile) in rows(step, "from") {
                    self.pile(from, pile.as_str().unwrap_or(""), &under(&at, n));
                }
            }
            "perform" | "pull" => {
                for key in ["from", "to", "reshuffle_from"] {
                    if !step[key].is_null() {
                        link(self, key, Changes, ZONES);
                    }
                }
                if !step["instead"].is_null() {
                    link(self, "instead", Reads, &["procedures"]);
                }
            }
            "slide" => {
                link(self, "of", Changes, &["offers"]);
                if !step["from"].is_null() {
                    link(self, "from", Changes, ZONES);
                }
                self.card(from, Reads, step, "card", path);
            }
            "prove" => link(self, "pile", Reads, ZONES),
            "refill" => link(self, "of", Changes, &["offers"]),
            "register" => link(self, "of", Reads, &["lists"]),
            "trick" => {
                link(self, "trick", Changes, &["tricks"]);
                self.card(from, Reads, step, "card", path);
            }
            "draw" => {
                link(self, "from", Changes, ZONES);
                link(self, "to", Changes, ZONES);
                link(self, "reshuffle_from", Changes, ZONES);
            }
            "shuffle" => {
                link(self, "zone", Changes, ZONES);
                link(self, "into", Changes, ZONES);
            }
            "move" => {
                link(self, "from", Changes, ZONES);
                link(self, "to", Changes, ZONES);
                self.card(from, Reads, step, "card", path);
            }
            "place" => {
                link(self, "zone", Changes, ZONES);
                self.card(from, Reads, step, "card", path);
            }
            "amend" | "exhaust" | "ready" => self.card(from, Changes, step, "card", path),
            "reveal" | "search" => {
                link(self, "zone", Reads, ZONES);
                self.card(from, Reads, step, "card", path);
            }
            "face" => {
                link(self, "resource", Changes, RES);
                self.each(from, Changes, &["dice"], path);
            }
            "pool" => {
                self.each(from, Reads, &["dice"], path);
                for (symbol, id) in members(step, "gives") {
                    let at = under(&under(path, "gives"), symbol);
                    self.to(from, Changes, RES, id.as_str().unwrap_or(""), &at);
                }
                told.push("gives");
            }
            // Whose turn it is, and when the phase is over.
            "turn" => self.each(from, Changes, &["phases"], path),
            "board" => link(self, "board", Changes, &["boards"]),
            "react" => link(self, "blow", Reads, &["blows"]),
            "strike" => link(self, "penalty", Reads, RES),
            "effect" => {
                link(self, "resource", Changes, RES);
                self.field(
                    from,
                    Reads,
                    ZONES,
                    &step["while"],
                    "zone",
                    &under(path, "while"),
                );
                let clock = &step["on_expire"];
                self.field(
                    from,
                    Changes,
                    &["tracks"],
                    clock,
                    "clock",
                    &under(path, "on_expire"),
                );
                told.extend(["while", "on_expire"]);
            }
            "emit" if step["event"] == "learn" => {
                let at = under(path, "payload");
                self.field(from, Changes, &["facts"], &step["payload"], "fact", &at);
            }
            "unlock" => {
                // An ability may be one the book only describes.
                let known = named(step, "ability")
                    .is_some_and(|id| self.index.entry(&format!("procedures.{id}")).is_some());
                if known {
                    link(self, "ability", Unlocks, &["procedures"]);
                }
            }
            _ => {}
        }
        for (at, option) in rows(step, "options") {
            let at = under(&under(path, "options"), at);
            match named(option, "each") {
                Some("dice") => self.each(from, Reads, &["dice"], &under(&at, "each")),
                Some(pile) if pile.starts_with("zone.") => {
                    self.name(from, Reads, pile, &under(&at, "each"))
                }
                Some("lift.any") => {}
                Some(card) if card.starts_with("onto.") => {
                    self.name(from, Reads, &card[5..], &under(&at, "each"))
                }
                Some(trick) if trick.starts_with("trick.") => {
                    self.to(from, Reads, &["tricks"], &trick[6..], &under(&at, "each"))
                }
                Some(_) => self.field(from, Reads, RES, option, "each", &at),
                None => {}
            }
            self.expression(from, Needs, &option["when"], &under(&at, "when"));
            self.expression(from, Reads, &option["value"], &under(&at, "value"));
        }
        for (key, value) in step.as_object().into_iter().flatten() {
            let at = under(path, key);
            if NESTED.contains(&key.as_str()) {
                self.steps(from, value, &at);
            } else if !told.contains(&key.as_str()) {
                self.expression(from, Reads, value, &at);
            }
        }
    }

    /// Every row of these lists, for a step that uses whatever there is.
    fn each(&mut self, from: &str, how: How, lists: &[&str], path: &str) {
        let keys: Vec<String> = (self.index.entries.values())
            .filter(|entry| lists.contains(&entry.kind.as_str()))
            .map(|entry| entry.key.clone())
            .collect();
        for key in keys {
            self.add(from, how, key, path);
        }
    }

    fn procedure(&mut self, from: &str, row: &Value, path: &str) {
        for (at, cost) in rows(row, "cost") {
            let at = under(&under(path, "cost"), at);
            self.spend(from, cost, "resource", &at);
        }
        self.expression(
            from,
            How::Needs,
            &row["available"],
            &under(path, "available"),
        );
        for (at, slot) in rows(row, "inputs") {
            let at = under(&under(path, "inputs"), at);
            if let Some(name) = slot["source"]["ref"].as_str() {
                self.name(from, How::Reads, name, &under(&under(&at, "source"), "ref"));
            } else if !self.named_sources && row["player_action"] == true {
                // An older book fills a number from whatever shares its name.
                let name = named(slot, "name").unwrap_or("");
                let shared = ["resources", "values"]
                    .into_iter()
                    .find(|list| self.index.entry(&format!("{list}.{name}")).is_some());
                if let Some(list) = shared.filter(|_| slot["type"] == "number") {
                    self.to(from, How::Reads, &[list], name, &under(&at, "name"));
                }
            }
        }
        let most = under(&under(path, "whole"), "most");
        for (at, node) in rows(&row["whole"], "most") {
            self.expression(from, How::Reads, node, &under(&most, at));
        }
        let to = under(&under(path, "responds"), "to");
        for (at, event) in rows(&row["responds"], "to") {
            // It can answer another answer, which it names.
            let other = event.as_str().and_then(|id| id.strip_prefix("response."));
            let list = &["procedures"];
            self.to(from, How::Needs, list, other.unwrap_or(""), &under(&to, at));
        }
        self.steps(from, &row["steps"], &under(path, "steps"));
    }

    fn effects(&mut self, from: &str, list: &Value, path: &str) {
        use How::{Calls, Changes, Unlocks};
        for (at, effect) in list.as_array().into_iter().flatten().enumerate() {
            let path = &under(path, at);
            let mut link = |key: &str, how: How, list: &str| {
                self.field(from, how, &[list], effect, key, path);
            };
            let taken = effect["remove"] == true;
            match effect["do"].as_str().unwrap_or("") {
                "change" => link("resource", Changes, "resources"),
                "clock" => link("track", Changes, "tracks"),
                "learn" => link("fact", Changes, "facts"),
                "status" => link("status", Changes, "conditions"),
                "injure" => {
                    link("spot", Changes, "spots");
                    link("injury", Changes, "injuries")
                }
                "bond" => {
                    link("about", Changes, "factions");
                    link("bond", Changes, "bonds")
                }
                "mark" => link("study", Changes, "studies"),
                "teach" => link("power", Unlocks, "powers"),
                "break" => link("power", Changes, "powers"),
                "go" => link("place", Calls, "places"),
                "climate" => {
                    link("climate", Changes, "climates");
                    link("place", Changes, "places");
                }
                "gain" => link("item", Unlocks, "items"),
                "lose" => link("item", Changes, "items"),
                "grant" if taken => link("ability", Changes, "procedures"),
                "grant" => link("ability", Unlocks, "procedures"),
                "token" => link("token", Changes, "tokens"),
                "draw" => {
                    link("from", Changes, "zones");
                    link("to", Changes, "zones");
                }
                "table" => link("table", Calls, "tables"),
                "calm" => link("foe", Changes, "foes"),
                // The rest name parts of an adventure, which a book does not hold.
                _ => {}
            }
        }
    }

    fn need(&mut self, from: &str, need: &Value, path: &str) {
        let (key, list) = match need["is"].as_str().unwrap_or("") {
            "resource" => ("resource", "resources"),
            "clock" => ("track", "tracks"),
            "fact" => ("fact", "facts"),
            "status" => ("status", "conditions"),
            "climate" => ("climate", "climates"),
            "place" => ("place", "places"),
            "item" => ("item", "items"),
            "reward" => ("reward", "rewards"),
            "token" => ("token", "tokens"),
            "said" => {
                let said = need["said"].as_str().unwrap_or("");
                let scene = said.split('/').next().unwrap_or("");
                return self.to(from, How::Needs, &["scenes"], scene, &under(path, "said"));
            }
            "hurt" => {
                self.field(from, How::Needs, &["spots"], need, "spot", path);
                ("injury", "injuries")
            }
            "bond" => {
                self.field(from, How::Needs, &["factions"], need, "about", path);
                ("bond", "bonds")
            }
            "career" => ("career", "careers"),
            "advance" => ("advance", "advances"),
            "power" => ("power", "powers"),
            "tag" => {
                let tag = &need["tag"];
                let tagged: Vec<String> = (self.index.rows.iter())
                    .filter(|(key, _)| key.starts_with("journeys.items."))
                    .filter(|(_, rows)| rows.iter().any(|row| rows_hold(row, "tags", tag)))
                    .map(|(key, _)| key.clone())
                    .collect();
                for key in tagged {
                    self.add(from, How::Needs, key, &under(path, "tag"));
                }
                return;
            }
            _ => return,
        };
        self.field(from, How::Needs, &[list], need, key, path);
    }

    fn check(&mut self, from: &str, check: &Value, path: &str) {
        self.field(from, How::Calls, &["procedures"], check, "uses", path);
        self.field(from, How::Reads, &["resources"], check, "opposed", path);
        for (at, id) in rows(check, "plus") {
            let at = under(&under(path, "plus"), at);
            let id = id.as_str().unwrap_or("");
            self.to(from, How::Reads, &["resources"], id, &at);
        }
        let own = check.is_object() && check["uses"].is_null();
        if own && self.index.entries.contains_key(ROLLS) {
            self.add(from, How::Reads, ROLLS.into(), path);
        }
    }

    fn harm(&mut self, from: &str, harm: &Value, path: &str) {
        self.field(from, How::Changes, &["resources"], harm, "resource", path);
        self.field(from, How::Reads, &["resources"], harm, "less", path);
    }

    fn bonuses(&mut self, from: &str, row: &Value, path: &str) {
        for (at, bonus) in rows(row, "bonuses") {
            let at = under(&under(path, "bonuses"), at);
            let Some(to) = named(bonus, "to") else {
                self.add(from, How::Changes, ROLLS.into(), &at);
                continue;
            };
            // A bonus may name a rule that an attack, a topic or a way becomes.
            let made = (self.index.entries.values())
                .find(|entry| entry.kind == "offers" && entry.id == to)
                .map(|entry| entry.key.clone());
            match made {
                Some(key) => self.add(from, How::Changes, key, &under(&at, "to")),
                None => self.to(from, How::Changes, &["procedures"], to, &under(&at, "to")),
            }
        }
    }

    /// The parts that everything a player can do shares.
    fn deed(&mut self, from: &str, deed: &Value, path: &str) {
        for (at, need) in rows(deed, "needs") {
            self.need(from, need, &under(&under(path, "needs"), at));
        }
        for (at, cost) in rows(deed, "cost") {
            let at = under(&under(path, "cost"), at);
            self.spend(from, cost, "resource", &at);
            self.need(from, &cost["when"], &under(&at, "when"));
        }
        self.spend(from, &deed["boost"], "resource", &under(path, "boost"));
        self.check(from, &deed["check"], &under(path, "check"));
        for key in ["gives", "success", "failure", "each_turn", "falls", "enter"] {
            self.effects(from, &deed[key], &under(path, key));
        }
        for (at, pick) in rows(deed, "choose") {
            let at = under(&under(path, "choose"), at);
            self.effects(from, &pick["gives"], &under(&at, "gives"));
        }
        self.bonuses(from, deed, path);
    }

    /// A map whose keys name rows, such as what each place holds.
    fn keys(&mut self, from: &str, how: How, list: &str, node: &Value, key: &str, path: &str) {
        for (id, _) in members(node, key) {
            self.to(from, how, &[list], id, &under(&under(path, key), id));
        }
    }

    fn journey_row(&mut self, list: &str, from: &str, row: &Value, path: &str) {
        use How::{Calls, Changes, Needs, Reads, Unlocks};
        self.deed(from, row, path);
        match list {
            "topics" => {
                let person = named(row, "person").unwrap_or("");
                // Most people stand in the adventure, not in the book.
                if self.index.entry(&format!("kit.npcs.{person}")).is_some() {
                    self.field(from, Needs, &["npcs"], row, "person", path);
                }
            }
            "doings" => self.field(from, Needs, &["places"], row, "place", path),
            "attempts" => {
                self.field(from, Needs, &["places"], row, "place", path);
                for (at, test) in rows(row, "tests") {
                    let at = under(&under(path, "tests"), at);
                    self.check(from, &test["check"], &under(&at, "check"));
                }
                for (at, stakes) in rows(row, "stakes") {
                    self.deed(from, stakes, &under(&under(path, "stakes"), at));
                }
            }
            "spots" => {
                for (at, hurt) in rows(row, "hurts") {
                    let at = under(&under(path, "hurts"), at);
                    self.field(from, Changes, &["injuries"], hurt, "injury", &at);
                }
            }
            "injuries" => {
                self.field(from, Changes, &["injuries"], row, "leaves", path);
                self.deed(from, &row["care"], &under(path, "care"));
            }
            "careers" => {
                for key in ["joins", "serves", "leaves"] {
                    self.deed(from, &row[key], &under(path, key));
                }
                for (key, how, list) in [
                    ("requires", Needs, "advances"),
                    ("exits", Unlocks, "careers"),
                ] {
                    for (at, id) in rows(row, key) {
                        let at = under(&under(path, key), at);
                        self.to(from, how, &[list], id.as_str().unwrap_or(""), &at);
                    }
                }
            }
            "advances" => {
                for (at, id) in rows(row, "careers") {
                    let at = under(&under(path, "careers"), at);
                    self.to(from, Needs, &["careers"], id.as_str().unwrap_or(""), &at);
                }
            }
            "powers" => {
                for key in ["learns", "prepares"] {
                    self.deed(from, &row[key], &under(path, key));
                }
                self.field(from, Reads, &["resources"], row, "room", path);
                self.effects(from, &row["broken"], &under(path, "broken"));
                let at = under(path, "holds");
                let hold = &row["holds"];
                for (index, cost) in rows(hold, "upkeep") {
                    let at = under(&under(&at, "upkeep"), index);
                    self.field(from, Changes, &["resources"], cost, "resource", &at);
                }
                for (index, need) in rows(hold, "needs") {
                    self.need(from, need, &under(&under(&at, "needs"), index));
                }
                for key in ["each_turn", "falls"] {
                    self.effects(from, &hold[key], &under(&at, key));
                }
            }
            "crafts" => {
                self.deed(from, &row["works_out"], &under(path, "works_out"));
                for key in ["pays", "covers"] {
                    self.field(from, Reads, &["resources"], row, key, path);
                }
                for (index, part) in rows(row, "parts") {
                    let at = under(&under(path, "parts"), index);
                    for (index, one) in rows(part, "options") {
                        let at = under(&under(&at, "options"), index);
                        self.field(from, Reads, &["resources"], one, "adds", &at);
                        self.effects(from, &one["gives"], &under(&at, "gives"));
                        for (index, need) in rows(one, "needs") {
                            self.need(from, need, &under(&under(&at, "needs"), index));
                        }
                    }
                }
            }
            "studies" => self.field(from, Reads, &["resources"], row, "ability", path),
            "bonds" => self.deed(from, &row["made"], &under(path, "made")),
            "claims" => {
                self.field(from, Needs, &["bonds"], row, "bond", path);
                for (at, pick) in rows(row, "answers") {
                    let at = under(&under(path, "answers"), at);
                    self.effects(from, &pick["gives"], &under(&at, "gives"));
                }
            }
            "dues" => self.field(from, Reads, &["bonds"], row, "bond", path),
            "scenes" => {
                self.field(from, Needs, &["places"], row, "place", path);
                for (at, add) in rows(row, "adds") {
                    self.deed(from, add, &under(&under(path, "adds"), at));
                }
            }
            "alarms" => self.field(from, Reads, &["tracks"], row, "track", path),
            "tables" => {
                for (at, band) in rows(row, "rows") {
                    let at = under(&under(path, "rows"), at);
                    self.effects(from, &band["gives"], &under(&at, "gives"));
                }
            }
            "items" => {
                self.field(from, Reads, &["slots"], row, "slot", path);
                for (at, id) in rows(row, "grants") {
                    let at = under(&under(path, "grants"), at);
                    let id = id.as_str().unwrap_or("");
                    self.to(from, Unlocks, &["procedures"], id, &at);
                }
                self.deed(from, &row["used"], &under(path, "used"));
            }
            "attacks" => {
                if let Some(id) = named(row, "weapon") {
                    // The item makes the attack possible. The attack names the item.
                    match self.index.entry(&format!("journeys.items.{id}")) {
                        Some(item) => {
                            let item = item.key.clone();
                            self.add(&item, Unlocks, from.into(), &under(path, "weapon"));
                        }
                        None => self.field(from, Needs, &["items"], row, "weapon", path),
                    }
                }
                self.harm(from, &row["harm"], &under(path, "harm"));
                let answered = named(row, "answered").is_some_and(|word| word != "never");
                if answered {
                    self.each(from, Calls, &["foes"], &under(path, "answered"));
                }
            }
            "defences" => self.harm(from, &row["harm"], &under(path, "harm")),
            "foes" => {
                self.keys(from, Changes, "resources", row, "starts", path);
                self.keys(from, Changes, "resources", row, "reads", path);
                self.field(from, Reads, &["resources"], row, "health", path);
                for (at, part) in rows(row, "parts") {
                    self.deed(from, part, &under(&under(path, "parts"), at));
                }
                for (at, one) in rows(row, "moves") {
                    let at = under(&under(path, "moves"), at);
                    self.deed(from, one, &at);
                    self.harm(from, &one["harm"], &under(&at, "harm"));
                    for (slot, id) in rows(one, "answers") {
                        let slot = under(&under(&at, "answers"), slot);
                        let id = id.as_str().unwrap_or("");
                        self.to(from, Calls, &["defences"], id, &slot);
                    }
                    if rows(one, "answers").next().is_none() {
                        self.each(from, Calls, &["defences"], &at);
                    }
                }
            }
            _ if CARD_LISTS.contains(&list) => {
                let moved = if list == "triggers" { Reads } else { Changes };
                for key in ["from", "to", "refill", "enters"] {
                    self.field(from, moved, &["zones"], row, key, path);
                }
                self.field(from, Reads, &["zones"], row, "opposes", path);
                self.field(from, Reads, &["cards"], row, "card", path);
                self.spend(from, row, "pays", path);
                self.keys(from, Reads, "cards", row, "prices", path);
            }
            _ => {}
        }
    }

    fn place(&mut self, from: &str, row: &Value, path: &str) {
        self.field(from, How::Reads, &["climates"], row, "climate", path);
        self.effects(from, &row["enter"], &under(path, "enter"));
        self.keys(from, How::Changes, "resources", row, "holds", path);
        for (at, edge) in rows(row, "connections") {
            let at = under(&under(path, "connections"), at);
            match edge.as_str() {
                Some(to) => self.to(from, How::Calls, &["places"], to, &at),
                None => self.field(from, How::Calls, &["places"], edge, "to", &at),
            }
            self.deed(from, edge, &at);
        }
    }

    fn link(&mut self, book: &Value, settings: &Value, document: &Value, homes: &Homes) {
        use How::{Calls, Changes, Needs, Reads};
        let doc = homes.document;
        let play = &document["journeys"];
        self.offer_rows(book, document);
        self.every_roll(book, play);

        for (at, row) in rows(document, "procedures") {
            let from = format!("procedures.{}", named(row, "id").unwrap_or(""));
            self.procedure(&from, row, &under(&under(doc, "procedures"), at));
        }
        for (at, row) in rows(document, "values") {
            let id = named(row, "id").unwrap_or("");
            if settings.get(id).is_some() {
                // The setting is the number this value opens with.
                let from = format!("values.{id}");
                let path = under(&under(doc, "values"), at);
                self.add(&from, Reads, format!("rules.{id}"), &path);
            }
        }
        for (at, row) in rows(document, "derived") {
            let from = format!("derived.{}", named(row, "id").unwrap_or(""));
            let path = under(&under(doc, "derived"), at);
            self.expression(&from, Reads, &row["base"], &under(&path, "base"));
        }
        for (at, row) in rows(document, "modifiers") {
            let from = format!("modifiers.{}", named(row, "id").unwrap_or(""));
            let path = under(&under(doc, "modifiers"), at);
            self.field(&from, Changes, &["derived"], row, "on", &path);
            let of = row["of"].as_array().into_iter().flatten().enumerate();
            for (at, id) in of.filter_map(|(at, id)| Some((at, id.as_str()?))) {
                let at = under(&under(&path, "of"), at);
                self.to(&from, Changes, &["modifiers"], id, &at);
            }
            for key in ["by", "when"] {
                self.expression(&from, Reads, &row[key], &under(&path, key));
            }
        }
        for list in ["resources", "tracks"] {
            for (at, row) in rows(document, list) {
                let from = format!("{list}.{}", named(row, "id").unwrap_or(""));
                let at = under(&under(&under(doc, list), at), "sheet");
                for (key, part) in [("field", "fields"), ("track", "tracks")] {
                    let to = named(&row["sheet"], key)
                        .and_then(|id| self.index.entry(&format!("character.{part}.{id}")))
                        .map(|entry| entry.key.clone());
                    if let Some(to) = to {
                        self.add(&from, Reads, to, &under(&at, key));
                    }
                }
            }
        }
        for (list, kind) in SCORING {
            for (at, row) in rows(&document["scoring"], list) {
                let place = at.to_string();
                let from = format!("{kind}.{}", named(row, "id").unwrap_or(&place));
                let at = under(&under(&under(doc, "scoring"), list), at);
                self.expression(&from, Reads, &row["count"], &under(&at, "count"));
                self.expression(&from, Needs, &row["needs"], &under(&at, "needs"));
            }
        }
        self.phases(document, &under(&under(doc, "turns"), "phases"));
        for (at, row) in rows(document, "boards") {
            let board = format!("boards.{}", named(row, "id").unwrap_or(""));
            let path = under(&under(doc, "boards"), at);
            self.prices(&board, row, &path);
            for (at, rule) in rows(row, "happens") {
                let at = under(&under(&path, "happens"), at);
                self.field(&board, How::Calls, &["procedures"], rule, "procedure", &at);
            }
        }
        for list in ["ends", "events"] {
            for (at, row) in rows(document, list) {
                let place = at.to_string();
                let from = format!("{list}.{}", named(row, "id").unwrap_or(&place));
                let at = under(&under(&under(doc, list), at), "when");
                self.field(&from, Needs, &["resources"], &row["when"], "resource", &at);
                self.field(&from, Needs, &["tracks"], &row["when"], "track", &at);
            }
        }
        for list in ["climbs", "layouts"] {
            for (at, row) in rows(document, list) {
                let from = format!("{list}.{}", named(row, "id").unwrap_or(""));
                let at = under(&under(doc, list), at);
                for key in ["hand", "table", "taken"] {
                    self.field(&from, Changes, &["zones"], row, key, &at);
                }
                let shapes = under(&at, "groups");
                for (n, shape) in row["groups"].as_array().into_iter().flatten().enumerate() {
                    let id = shape.as_str().unwrap_or("");
                    self.to(&from, Reads, &["groups"], id, &under(&shapes, n));
                }
            }
        }
        for (at, row) in rows(document, "columns") {
            let from = format!("columns.{}", named(row, "id").unwrap_or(""));
            let at = under(&under(doc, "columns"), at);
            for list in ["piles", "spare"] {
                for (n, pile) in rows(row, list) {
                    let (id, at) = (pile.as_str().unwrap_or(""), under(&under(&at, list), n));
                    self.to(&from, Changes, &["zones"], id, &at);
                }
            }
            self.field(&from, Changes, &["zones"], row, "to", &at);
            self.field(&from, Reads, &["groups"], row, "whole", &at);
        }
        for (at, row) in rows(document, "cards") {
            let from = format!("cards.{}", named(row, "id").unwrap_or(""));
            let at = under(&under(doc, "cards"), at);
            self.field(&from, Reads, &["cards"], row, "of", &at);
            for (n, card) in rows(row, "needs") {
                let at = under(&under(&at, "needs"), n);
                self.to(&from, Needs, &["cards"], card.as_str().unwrap_or(""), &at);
            }
        }
        for (at, row) in rows(document, "offers") {
            let from = format!("offers.{}", named(row, "id").unwrap_or(""));
            let at = under(&under(doc, "offers"), at);
            self.field(&from, Changes, &["zones"], row, "pile", &at);
            self.field(&from, Changes, &["zones"], row, "from", &at);
        }
        for (at, row) in rows(document, "in_play") {
            let from = format!("in_play.{}", named(row, "id").unwrap_or(""));
            let at = under(&under(doc, "in_play"), at);
            for (n, pile) in rows(row, "piles") {
                let at = under(&under(&at, "piles"), n);
                self.to(&from, Changes, &["zones"], pile.as_str().unwrap_or(""), &at);
            }
        }
        for (at, row) in rows(document, "lists") {
            let from = format!("lists.{}", named(row, "id").unwrap_or(""));
            let at = under(&under(doc, "lists"), at);
            for (n, part) in rows(row, "parts") {
                let at = under(&under(&at, "parts"), n);
                self.field(&from, Reads, &["zones"], part, "pile", &at);
            }
            self.field(&from, Changes, &["zones"], row, "keep", &at);
            for (n, card) in rows(row, "banned") {
                let at = under(&under(&at, "banned"), n);
                self.to(&from, Reads, &["cards"], card.as_str().unwrap_or(""), &at);
            }
            for (card, _) in members(row, "limited") {
                let at = under(&under(&at, "limited"), card);
                self.to(&from, Reads, &["cards"], card, &at);
            }
        }
        for (at, row) in rows(document, "tricks") {
            let from = format!("tricks.{}", named(row, "id").unwrap_or(""));
            let at = under(&under(doc, "tricks"), at);
            for key in ["hand", "table", "taken"] {
                self.field(&from, Changes, &["zones"], row, key, &at);
            }
            let trump = under(&at, "trump");
            self.field(&from, Reads, &["zones"], &row["trump"], "last_in", &trump);
        }
        for (at, row) in rows(document, "zones") {
            let from = format!("zones.{}", named(row, "id").unwrap_or(""));
            let at = under(&under(doc, "zones"), at);
            let opening = under(&at, "initial");
            for (slot, card) in rows(row, "initial") {
                let id = card.as_str().or(named(card, "id")).unwrap_or("");
                self.to(&from, Reads, &["cards"], id, &under(&opening, slot));
            }
            for (seat, cards) in members(row, "starts") {
                let at = under(&under(&at, "starts"), seat);
                for (slot, card) in cards.as_array().into_iter().flatten().enumerate() {
                    let id = card.as_str().unwrap_or("");
                    self.to(&from, Reads, &["cards"], id, &under(&at, slot));
                }
            }
        }

        for (at, row) in rows(book, "cases") {
            let from = format!("cases.{}", named(row, "id").unwrap_or(""));
            let path = under(&under("/cases", at), "rule");
            let rule = named(row, "rule").unwrap_or("");
            match self.index.entry(rule).map(|entry| entry.key.clone()) {
                Some(rule) => self.add(&from, Calls, rule, &path),
                None if rule.is_empty() => {}
                None => self.index.missing.push(Missing {
                    from,
                    kind: "procedures".into(),
                    id: rule.into(),
                    path,
                }),
            }
        }

        let at = under(doc, "journeys");
        for (home, lists) in [
            ("", JOURNEY_LISTS),
            ("fight", FIGHT_LISTS),
            ("cards", CARD_LISTS),
        ] {
            let (node, base) = if home.is_empty() {
                (play, at.clone())
            } else {
                (&play[home], under(&at, home))
            };
            for list in lists {
                for (slot, row) in rows(node, list) {
                    let from = format!("journeys.{list}.{}", named(row, "id").unwrap_or(""));
                    self.journey_row(list, &from, row, &under(&under(&base, list), slot));
                }
            }
        }
        let fight = under(&at, "fight");
        let defeat = &play["fight"]["defeat"];
        let path = under(&fight, "defeat");
        self.field(
            "journeys.defeat",
            Needs,
            &["resources"],
            defeat,
            "resource",
            &path,
        );
        let dying = under(&at, "body");
        let rules = &play["body"];
        self.field(
            "journeys.body",
            Needs,
            &["resources"],
            rules,
            "health",
            &dying,
        );
        for key in ["help", "revive"] {
            self.deed("journeys.body", &rules[key], &under(&dying, key));
        }
        let travel = under(&at, "travel");
        self.field(
            "journeys.travel",
            Reads,
            &["places"],
            &play["travel"],
            "start",
            &travel,
        );
        let cards = &play["cards"];
        let path = under(&at, "cards");
        let from = "journeys.cards";
        for list in ["shuffled", "face_down"] {
            for (slot, id) in rows(cards, list) {
                let slot = under(&under(&path, list), slot);
                self.to(from, Changes, &["zones"], id.as_str().unwrap_or(""), &slot);
            }
        }
        for (slot, deal) in rows(cards, "deals") {
            let slot = under(&under(&path, "deals"), slot);
            self.field(from, Changes, &["zones"], deal, "from", &slot);
            self.field(from, Changes, &["zones"], deal, "to", &slot);
        }
        self.keys(from, Changes, "zones", cards, "capacity", &path);
        self.keys(from, Changes, "zones", cards, "reshuffle", &path);
        for (pile, back) in members(cards, "reshuffle") {
            let at = under(&under(&path, "reshuffle"), pile);
            self.to(from, Changes, &["zones"], back.as_str().unwrap_or(""), &at);
        }
        for (id, row) in members(&book["world"], "places") {
            let from = format!("world.places.{id}");
            self.place(&from, row, &under("/world/places", id));
        }
    }

    /// Bonuses that name no rule raise every roll. Without one there is no need
    /// to say that a rule rolls.
    fn every_roll(&mut self, book: &Value, play: &Value) {
        if raises_every_roll(play) || raises_every_roll(&book["world"]["places"]) {
            self.index.entries.insert(
                ROLLS.into(),
                Entry {
                    key: ROLLS.into(),
                    kind: "rolls".into(),
                    id: "every".into(),
                    title: "Every roll".into(),
                    paths: Vec::new(),
                },
            );
        }
    }

    /// Every price on a board, wherever it stands. A kind that is not one of the
    /// book's numbers is movement, which no rule keeps.
    fn prices(&mut self, from: &str, node: &Value, path: &str) {
        match node {
            Value::Array(list) => {
                for (at, row) in list.iter().enumerate() {
                    self.prices(from, row, &under(path, at));
                }
            }
            Value::Object(map) => {
                for (key, value) in map {
                    let at = under(path, key);
                    if !["step", "diagonal_step", "price"].contains(&key.as_str()) {
                        self.prices(from, value, &at);
                        continue;
                    }
                    for kind in value.as_object().into_iter().flat_map(Map::keys) {
                        if kind != crate::boards::play::MOVE {
                            self.to(from, How::Reads, &["resources"], kind, &under(&at, kind));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// A phase puts players in order by a number, and a rule that players can use
    /// waits for a phase that allows it.
    fn phases(&mut self, document: &Value, at: &str) {
        for (slot, row) in rows(&document["turns"], "phases") {
            let phase = format!("phases.{}", named(row, "id").unwrap_or(""));
            let path = under(at, slot);
            self.expression(&phase, How::Reads, &row["order"], &under(&path, "order"));
            // What is open after a pass may be listed apart.
            let listed = |key: &str| -> Vec<(String, String)> {
                let rows = row[key].as_array().into_iter().flatten().enumerate();
                rows.filter_map(|(n, id)| {
                    let at = under(&under(&path, key), n);
                    Some((format!("offers.{}", id.as_str()?), at))
                })
                .collect()
            };
            let allows: Vec<(String, String)> = match row["actions"].as_array() {
                Some(_) => [listed("actions"), listed("after_pass")].concat(),
                None => (self.index.entries.values())
                    .filter(|entry| entry.kind == "offers")
                    .map(|entry| (entry.key.clone(), path.clone()))
                    .collect(),
            };
            for (offer, at) in allows {
                if self.index.entry(&offer).is_none() {
                    let id = offer.trim_start_matches("offers.");
                    self.to(&phase, How::Reads, &["offers"], id, &at);
                }
                let made = |link: &&Link| link.to == offer && link.how == How::Offers;
                let rules = self.index.links.iter().filter(made);
                let rules: BTreeSet<String> = rules.map(|link| link.from.clone()).collect();
                for rule in rules {
                    self.add(&rule, How::Needs, phase.clone(), &at);
                }
            }
        }
    }

    /// Everything a player could press, from the document a table opens.
    fn offer_rows(&mut self, book: &Value, document: &Value) {
        let made = whole(book).and_then(|document| journeys::expand(&document));
        let made = made.unwrap_or_else(|_| document.clone());
        for (_, row) in rows(&made, "procedures") {
            if row["player_action"] != true {
                continue;
            }
            let id = named(row, "id").unwrap_or("");
            let key = format!("offers.{id}");
            let entry = Entry {
                key: key.clone(),
                kind: "offers".into(),
                id: id.into(),
                title: named(row, "label").unwrap_or(id).into(),
                paths: Vec::new(),
            };
            self.index.entries.insert(key.clone(), entry);
            for (from, path) in self.sources(book, row) {
                if let Some(offer) = self.index.entries.get_mut(&key) {
                    offer.paths.push(path.clone());
                }
                self.add(&from, How::Offers, key.clone(), &path);
            }
        }
    }

    /// The definitions that a row a player can press was made from.
    fn sources(&self, book: &Value, row: &Value) -> Vec<(String, String)> {
        let id = named(row, "id").unwrap_or("");
        let from = named(&row["journey"], "from").unwrap_or("");
        let key = match row["journey"]["kind"].as_str() {
            None => format!("procedures.{id}"),
            Some("travel") => {
                let guard = &row["available"];
                let guard = if guard["journey"].is_null() {
                    &guard["all"][0]
                } else {
                    guard
                };
                let at = guard["journey"]["scope"]["at"].as_str().unwrap_or("");
                return self.way(book, from, at);
            }
            Some("foe") => {
                let foes = self.index.entries.values();
                return foes
                    .filter(|entry| entry.kind == "foes")
                    .map(|entry| (entry.key.clone(), entry.paths[0].clone()))
                    .collect();
            }
            Some(kind) => {
                let list = match kind {
                    "talk" => "topics",
                    "do" => "doings",
                    "attempt" | "again" => "attempts",
                    "scene" | "reword" => "scenes",
                    "care" => "injuries",
                    "bind" => "bonds",
                    "claim" => "claims",
                    "due" => "dues",
                    "join" | "serve" | "leave" => "careers",
                    "advance" => "advances",
                    "study" => "studies",
                    "learn" | "ready" | "power" | "drop" => "powers",
                    "craft" | "work" => "crafts",
                    "follow" | "help" | "revive" => return self.body_row(),
                    "reward" => "rewards",
                    "attack" => "attacks",
                    "draw" => "draws",
                    "play" => "plays",
                    "buy" => "markets",
                    "commit" => "commits",
                    "pass" => "passes",
                    _ => "items",
                };
                format!("journeys.{list}.{from}")
            }
        };
        let entry = self.index.entries.get(&key);
        entry
            .and_then(|entry| Some((key, entry.paths.first()?.clone())))
            .into_iter()
            .collect()
    }

    /// What happens as health runs out is one page, whoever it is about.
    fn body_row(&self) -> Vec<(String, String)> {
        let key = "journeys.body".to_string();
        let entry = self.index.entries.get(&key);
        let path = entry.and_then(|entry| entry.paths.first()).cloned();
        path.map(|path| (key, path)).into_iter().collect()
    }

    /// The connection behind one way out of a place. A way back is made from the
    /// connection of the other place.
    fn way(&self, book: &Value, id: &str, at: &str) -> Vec<(String, String)> {
        let places = &book["world"]["places"];
        let edge = |from: &str, to: &str| {
            let found = rows(&places[from], "connections").find(|(_, edge)| {
                (edge.as_str().or(named(edge, "to"))).is_some_and(|name| name == to)
            });
            let path = under(&under("/world/places", from), "connections");
            found.map(|(at, _)| (format!("world.places.{from}"), under(&path, at)))
        };
        let ends = (id.match_indices('-')).map(|(at, _)| (&id[..at], &id[at + 1..]));
        // An id may hold a dash itself, so the place it leaves from decides.
        ends.filter(|(from, _)| at.is_empty() || *from == at)
            .filter(|(from, to)| places[*from].is_object() && places[*to].is_object())
            .find_map(|(from, to)| edge(from, to).or_else(|| edge(to, from)))
            .into_iter()
            .collect()
    }

    /// The pages of the rulebook that describe a rule.
    fn offers(&mut self, book: &Value, document: &Value) {
        let links = &document["presents"]["studio_book"];
        let at = format!("{}/presents/studio_book", homes(book).document);
        for (procedure, link) in links.as_object().into_iter().flatten() {
            let (Some(chapter), Some(entry)) = (named(link, "chapter"), named(link, "entry"))
            else {
                continue;
            };
            let id = format!("{chapter}.{entry}");
            let key = format!("book.{id}");
            let path = under(&at, procedure);
            self.entry_as(key.clone(), "book", &id, entry, path.clone(), link);
            self.to(&key, How::Reads, &["procedures"], procedure, &path);
        }
    }

    /// What each control on a seat's screen shows.
    fn screens(&mut self, book: &Value, document: &Value) {
        for (face, zones) in members(book, "layout") {
            for (zone, controls) in zones.as_object().into_iter().flatten() {
                if zone == "off" {
                    continue;
                }
                let at = under(&under("/layout", face), zone);
                for (slot, control) in controls.as_array().into_iter().flatten().enumerate() {
                    let Some(id) = control.as_str() else { continue };
                    let key = format!("controls.{face}.{id}");
                    let path = under(&at, slot);
                    self.entry_as(key.clone(), "controls", id, id, path.clone(), control);
                    // Only a player's face offers actions.
                    let shown: &[&str] = match id {
                        "actions" | "authored_actions" if face != "gm" => &["offers"],
                        "authored_resources" => &["resources", "tracks"],
                        _ => &[],
                    };
                    for list in shown {
                        for target in self.visible(list, document) {
                            self.add(&key, How::Shows, target, &path);
                        }
                    }
                }
            }
        }
    }

    fn visible(&self, list: &str, document: &Value) -> Vec<String> {
        let aside: BTreeSet<&str> = (rows(document, list))
            .filter(|(_, row)| row["aside"] == true)
            .filter_map(|(_, row)| row["id"].as_str())
            .collect();
        (self.index.entries.values())
            .filter(|entry| entry.kind == list && !aside.contains(entry.id.as_str()))
            .map(|entry| entry.key.clone())
            .collect()
    }
}

fn rows_hold(row: &Value, key: &str, want: &Value) -> bool {
    rows(row, key).any(|(_, item)| item == want)
}
