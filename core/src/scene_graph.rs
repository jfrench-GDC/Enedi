//! A written table as a knowledge graph, and what each person in it can reach.
//!
//! The places, people, things and facts of the scenario are the nodes. What
//! play has found, moved, taken and told are the edges. The walk itself is
//! [`evidence_walk::evidence_of_campaign`], the same one a built-in game uses, so
//! the AI GM is held to one rule everywhere: a line may name only what its
//! knower reaches. Every player's reach bounds the scene. A person's own reach
//! bounds what that person says.

use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

use serde_json::{json, Map, Value};

use crate::evidence_walk;
use crate::provider::phrase_in_sentence;
use crate::remembered;
use crate::scenario_play::{self, document};
use crate::table_facts::{self, Looks, Standing};

/// The table's graph, and who sits at it. The engine decides what is true and
/// this follows it: a table keeps one, and brings it in step with every change
/// ([`crate::native_host::NativeHost::world`]). Nothing here is ever written back.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneGraph {
    graph: Value,
    here: String,
    seats: Vec<String>,
    counts: Vec<Standing>,
    looks: Vec<Looks>,
    memories: usize,
    /// What the rules count of everyone at the table, for the GM alone. It is
    /// nobody's to know in the story, so it is no node.
    rules: OnceLock<Value>,
}

/// A campaign with the graph that is in step with it.
#[derive(Debug, Clone)]
pub struct World {
    pub campaign: Value,
    pub graph: Arc<SceneGraph>,
}

/// The same, on loan. A campaign alone brings a graph made for it.
pub struct Seen<'a> {
    pub campaign: &'a Value,
    pub graph: Arc<SceneGraph>,
}

impl<'a> From<&'a World> for Seen<'a> {
    fn from(world: &'a World) -> Self {
        Self {
            campaign: &world.campaign,
            graph: world.graph.clone(),
        }
    }
}

impl<'a> From<&'a Value> for Seen<'a> {
    fn from(campaign: &'a Value) -> Self {
        Self {
            campaign,
            graph: Arc::new(SceneGraph::of(campaign)),
        }
    }
}

/// Someone a person knows of, though they may be somewhere else.
#[derive(Debug, PartialEq)]
pub struct Acquaintance {
    pub id: String,
    pub name: String,
    /// What the two are to each other, in the author's words. It may be empty.
    pub tie: String,
    /// What each is to the other, where both of their authored notes say it:
    /// "Halven is brother of Wren, and Wren is sister of Halven".
    pub both: String,
    /// How the one who knows them feels about them.
    pub feels: String,
    /// Where they live, when the one who knows them knows that place.
    pub home: String,
}

/// How a person knows a place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Familiar {
    /// They live or work there.
    Home,
    /// The author says that they know it well.
    Well,
    /// They have been there.
    Been,
    /// The way there is open, and one step from their home.
    Near,
    /// It is in what they know, and nothing says they have been there.
    HeardOf,
}

/// The ids in a list, or the one id written without a list.
pub(crate) fn names(value: &Value) -> impl Iterator<Item = &str> {
    let one = value.as_str();
    one.into_iter().chain(
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str),
    )
}

pub(crate) fn fight_node(at: usize) -> String {
    format!("fight:{at}")
}

/// Every fact, with who has learned it as a list. An author may write one line.
fn facts_of(campaign: &Value) -> Vec<Value> {
    let mut facts: Vec<Value> = rows(campaign, "facts").cloned().collect();
    for fact in &mut facts {
        if let Some(line) = fact["known_by"].as_str() {
            fact["known_by"] = line.split(',').map(str::trim).collect();
        }
    }
    facts
}

/// What a person's name begins with, which names nobody by itself.
const TITLES: &[&str] = &[
    "the", "old", "young", "mr", "mrs", "ms", "miss", "dr", "sir", "lady", "lord", "guard",
    "captain", "father", "mother", "sister", "brother",
];

/// The one person a line of notes names. A family name shared by two is nobody's.
fn person_named<'a>(doc: &'a Value, line: &str) -> Vec<&'a str> {
    let said: BTreeSet<&str> = line
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().next().is_some_and(char::is_uppercase))
        .collect();
    let called = |row: &'a Value| {
        std::iter::once(text(row, "name"))
            .chain(rows(row, "aliases").filter_map(Value::as_str))
            .flat_map(|name| name.split(|c: char| !c.is_alphanumeric()))
            .filter(|word| word.len() > 1 && !TITLES.contains(&word.to_lowercase().as_str()))
    };
    let mut out = Vec::new();
    for row in rows(doc, "npcs") {
        let named = called(row).any(|word| {
            said.contains(word)
                && !rows(doc, "npcs")
                    .any(|other| other["id"] != row["id"] && called(other).any(|own| own == word))
        });
        if named {
            out.push(text(row, "id"));
        }
    }
    out
}

/// What a note says that its owner is to `other`: "brother" in "brother of
/// Wren". A note that says anything more is not read this way.
pub(crate) fn role_of<'a>(note: &'a str, other: &str) -> Option<&'a str> {
    let (role, who) = note.trim().trim_end_matches('.').rsplit_once(" of ")?;
    let who = who.trim();
    let last = other.split_whitespace().last().unwrap_or(other);
    let theirs = who.eq_ignore_ascii_case(other) || who.eq_ignore_ascii_case(last);
    let role = role.trim();
    (theirs && !role.is_empty() && role.split_whitespace().count() < 3).then_some(role)
}

/// The links that lie in a person's loose notes on their ties, and not yet on
/// their sheet: each line, and whom it names.
pub fn unlinked(document: &Value, person: &str) -> Vec<(String, Vec<String>)> {
    let Some(row) = rows(document, "npcs").find(|row| row["id"] == person) else {
        return Vec::new();
    };
    let linked = |id: &str| rows(row, "knows").any(|known| known["person"] == id);
    notes(&row["relationships"])
        .into_iter()
        .map(|line| {
            let named = person_named(document, &line).into_iter();
            let named = named.filter(|id| *id != person && !linked(id));
            let named: Vec<String> = named.map(str::to_string).collect();
            (line, named)
        })
        .filter(|(_, named)| !named.is_empty())
        .collect()
}

/// What an author's line says before a name that the person does not know.
const UNKNOWN: &[&str] = &[
    "nothing of",
    "nothing about",
    "never heard of",
    "not know of",
    "not know about",
    "no idea",
];

/// The part of an author's line that is about something the person does not know.
fn denied(line: &str) -> Option<&str> {
    UNKNOWN
        .iter()
        .filter_map(|words| line.find(words))
        .min()
        .map(|at| &line[at..])
}

/// The people and places one person knows of from living where they do, and from
/// what the author gave them: (relation, id, data). Nobody hidden is among them,
/// and no place behind a lock, unless the author's own words for them say so.
fn acquainted(campaign: &Value, person: &Value) -> Vec<(&'static str, String, Value)> {
    let doc = document(campaign);
    let me = text(person, "id");
    let home = text(person, "location");
    let mut own = notes(&person["knowledge"]);
    own.extend(notes(&person["relationships"]));
    own.extend(notes(&person["motivations"]));
    let things: Vec<String> = rows(doc, "items")
        .filter(|item| {
            let name = scenario_play::bare_name(text(item, "name"));
            let named = |line: &String| phrase_in_sentence(line, name);
            !name.is_empty() && own.iter().any(|line| named(line) && denied(line).is_none())
        })
        .map(|item| text(item, "id").to_string())
        .collect();
    // The author's "knows nothing of" goes before what the map says.
    let strange: Vec<String> = own
        .iter()
        .filter_map(|line| denied(line).map(str::to_string))
        .chain(notes(&person["knowledge_boundaries"]))
        .collect();

    let mut places: Vec<(String, &str)> = Vec::new();
    if !home.is_empty() {
        places.push((home.to_string(), "home"));
        for near in scenario_play::ways(campaign, home) {
            if !places.iter().any(|(id, _)| *id == near) {
                places.push((near, "near"));
            }
        }
    }
    for place in rows(doc, "locations") {
        let id = text(place, "id");
        let name = scenario_play::bare_name(text(place, "name"));
        let heard = !name.is_empty() && own.iter().any(|line| phrase_in_sentence(line, name));
        if heard && !places.iter().any(|(known, _)| known == id) {
            places.push((id.to_string(), "heard_of"));
        }
    }

    let mapped = places.clone();
    let on_sheet = |id: &str| rows(person, "known_places").any(|row| row["place"] == id);
    let may_know = |id: &str| {
        let row = rows(doc, "locations").find(|row| row["id"] == id);
        let name = row.map_or("", |row| scenario_play::bare_name(text(row, "name")));
        name.is_empty() || !strange.iter().any(|line| phrase_in_sentence(line, name))
    };
    places.retain(|(id, _)| !on_sheet(id) && may_know(id));

    // What the author picked on the sheet goes before all of that.
    let mut picked: Vec<(String, &str)> = Vec::new();
    for row in rows(person, "known_places") {
        let id = text(row, "place");
        let how = match text(row, "how") {
            "never" => continue,
            _ if id == home => "home",
            "been" => "been",
            "heard" => "heard_of",
            "well" => "well",
            // A row that only says what they think of a place leaves the rest to the map.
            _ => mapped
                .iter()
                .find(|(place, _)| place == id)
                .map_or("well", |(_, how)| how),
        };
        picked.push((id.to_string(), how));
    }
    places.extend(picked);
    places.sort_by_key(|(id, _)| id != home);

    // Whom they are tied to comes first, with the words for it.
    let mut people: Vec<(String, String)> = Vec::new();
    let mut meet = |id: &str, tie: &str| match people.iter_mut().find(|(known, _)| known == id) {
        _ if id == me || id.is_empty() => {}
        Some((_, words)) if words.is_empty() => *words = tie.to_string(),
        Some((_, words)) if !tie.is_empty() => *words = format!("{words}; {tie}"),
        Some(_) => {}
        None => people.push((id.to_string(), tie.to_string())),
    };
    for row in rows(person, "knows") {
        meet(text(row, "person"), text(row, "tie"));
    }
    for tie in notes(&person["relationships"]) {
        for id in person_named(doc, &tie) {
            meet(id, &tie);
        }
    }
    // Words they have for anyone who asks. What a topic waits for may be a secret.
    let told = rows(&doc["play"], "topics")
        .filter(|topic| text(topic, "person") == me && topic["needs"].is_null())
        .flat_map(|topic| notes(&topic["says"]));
    for line in own.iter().cloned().chain(told) {
        for id in person_named(doc, &line) {
            meet(id, "");
        }
    }
    for other in rows(doc, "npcs").filter(|row| row["hidden"] != true) {
        let theirs = text(other, "location");
        if places
            .iter()
            .any(|(id, well)| id == theirs && !matches!(*well, "heard_of" | "been"))
        {
            meet(text(other, "id"), "");
        }
    }
    let nobody: Vec<&str> = strange
        .iter()
        .flat_map(|line| person_named(doc, line))
        .collect();
    let sheet = |list: &str, key: &str, id: &str, field: &str| {
        let row = rows(person, list).find(|row| row[key] == id);
        row.map_or("", |row| text(row, field)).to_string()
    };
    // "Why Wren went there" is a limit on what they know of her. Whom the author
    // ties them to, they know all the same.
    let listed = |id: &str| rows(person, "knows").any(|row| row["person"] == id);
    people.retain(|(id, tie)| !tie.is_empty() || listed(id) || !nobody.contains(&id.as_str()));
    // They know where to look for someone they are tied to, unless a lock is on
    // the way: whom the story hides stays hidden.
    let mut open = vec![home.to_string()];
    let mut at = 0;
    while at < open.len() {
        for next in scenario_play::ways(campaign, &open[at]) {
            if !open.contains(&next) {
                open.push(next);
            }
        }
        at += 1;
    }
    for (id, _) in people.iter().filter(|(_, tie)| !tie.is_empty()) {
        let other = rows(doc, "npcs").find(|row| row["id"] == id.as_str());
        let theirs = other
            .filter(|row| row["hidden"] != true)
            .map_or("", |row| text(row, "location"));
        if open.iter().any(|place| place == theirs)
            && !theirs.is_empty()
            && may_know(theirs)
            && !on_sheet(theirs)
            && !places.iter().any(|(known, _)| known == theirs)
        {
            places.push((theirs.to_string(), "heard_of"));
        }
    }
    let places = places.into_iter().map(|(id, well)| {
        let note = sheet("known_places", "place", &id, "note");
        ("knows_place", id, json!({"well": well, "note": note}))
    });
    let people = people.into_iter().map(|(id, tie)| {
        let feels = sheet("knows", "person", &id, "feels");
        // Small models read one side alone the wrong way round.
        let other = rows(doc, "npcs").find(|row| row["id"] == id.as_str());
        let both = other.and_then(|other| {
            let (mine, theirs) = (text(person, "name"), text(other, "name"));
            let role = |row: &Value, name: &str| {
                let notes = notes(&row["relationships"]);
                notes
                    .iter()
                    .find_map(|note| role_of(note, name).map(str::to_string))
            };
            let (i_am, they_are) = (role(person, theirs)?, role(other, mine)?);
            Some(format!(
                "{theirs} is {they_are} of {mine}, and {mine} is {i_am} of {theirs}"
            ))
        });
        let both = both.unwrap_or_default();
        (
            "knows_person",
            id,
            json!({"tie": tie, "both": both, "feels": feels}),
        )
    });
    let kept = rows(person, "hidden_things").enumerate().map(|(at, row)| {
        let id = match text(row, "item") {
            "" => thing_node(me, at),
            item => item.to_string(),
        };
        ("knows_thing", id, row.clone())
    });
    let things = things
        .into_iter()
        .filter(|id| !rows(person, "hidden_things").any(|row| row["item"] == id.as_str()))
        .map(|id| ("knows_thing", id, json!({})))
        .chain(kept);
    places.chain(people).chain(things).collect()
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

fn rows<'a>(row: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    row[key].as_array().into_iter().flatten()
}

/// What one person is made of: all that the author wrote of them, by field.
/// A secret joins what they know once a player has learned what it waits for,
/// and an order leaves it once a player has learned what ends it.
fn mind(campaign: &Value, person: &Value, place: &str) -> Value {
    let mut out = json!({"location": place, "home": text(person, "location")});
    for key in MIND {
        out[*key] = json!(notes(&person[*key]));
    }
    let orders = rows(person, "orders").filter(|row| {
        let ends = text(row, "ends");
        ends.is_empty() || !scenario_play::players_know(campaign, ends)
    });
    let mut knowledge = notes(&person["knowledge"]);
    knowledge.extend(orders.map(|row| text(row, "text").to_string()));
    out["knowledge"] = json!(knowledge);
    let (told, kept): (Vec<&Value>, Vec<&Value>) = rows(person, "secrets").partition(|row| {
        let needs = text(row, "needs");
        !needs.is_empty() && scenario_play::players_know(campaign, needs)
    });
    let told: Vec<&str> = told.into_iter().map(|row| text(row, "text")).collect();
    out["ready_to_tell"] = json!(told);
    out["keeps_back"] = json!(!kept.is_empty());
    let until = kept.into_iter().map(|row| text(row, "until"));
    out["bonds"] = json!(crate::bonds::known_to(campaign, text(person, "id")));
    out["until_then"] = json!(until.filter(|words| !words.is_empty()).collect::<Vec<_>>());
    out
}

/// The fields that say what anyone who sees a character sees.
pub const LOOKS: &[&str] = &[
    "appearance",
    "clothing",
    "movement",
    "distinguishing_features",
];

/// The fields of a person that are the author's words for them.
const MIND: &[&str] = &[
    "aliases",
    "pronouns",
    "age",
    "origin",
    "short_description",
    "appearance",
    "movement",
    "clothing",
    "distinguishing_features",
    "personality",
    "values",
    "motivations",
    "fears",
    "backstory",
    "voice",
    "mannerisms",
    "dialogue_exemplars",
    "relationships",
    "knowledge",
    "false_beliefs",
    "knowledge_boundaries",
];

/// A thing that only one person knows of, and that is no item of the scenario.
fn thing_node(person: &str, at: usize) -> String {
    format!("thing:{person}:{at}")
}

fn feature_node(place: &str, feature: &str) -> String {
    format!("{place}#{feature}")
}

/// A note an author wrote as one line, a list, or a name with a line each.
pub(crate) fn notes(value: &Value) -> Vec<String> {
    let lines: Vec<String> = match value {
        Value::String(words) => vec![words.trim().to_string()],
        Value::Array(rows) => rows.iter().flat_map(notes).collect(),
        Value::Object(rows) => rows
            .iter()
            .map(|(name, row)| format!("{name}: {}", notes(row).join("; ")))
            .collect(),
        _ => Vec::new(),
    };
    lines.into_iter().filter(|line| !line.is_empty()).collect()
}

impl SceneGraph {
    pub fn of(campaign: &Value) -> Self {
        Self::recalling(campaign, remembered::of(campaign))
    }

    /// The same, for a campaign whose `memories` are kept beside it.
    pub(crate) fn recalling(campaign: &Value, memories: Vec<&Value>) -> Self {
        Self::written(campaign, memories, table_facts::readings(campaign))
    }

    /// The story alone, without what the rules count: enough for what a seat sees.
    pub(crate) fn story(campaign: &Value) -> Self {
        Self::written(campaign, Vec::new(), Default::default())
    }

    fn written(
        campaign: &Value,
        memories: Vec<&Value>,
        (counts, looks): (Vec<Standing>, Vec<Looks>),
    ) -> Self {
        let doc = document(campaign);
        let here = text(campaign, "current_location").to_string();
        let seats = scenario_play::seats(campaign);
        let progress = &campaign["progress"];
        let mut nodes = Map::new();
        let mut edges = Vec::new();
        let mut node = |id: &str, kind: &str, name: &str, data: Value| {
            if !id.is_empty() {
                nodes.insert(
                    id.into(),
                    json!({"id": id, "kind": kind, "name": name, "data": data}),
                );
            }
        };
        let edge = |from: &str, to: &str, relation: &str| json!({"src": from, "dst": to, "relation": relation});

        for place in rows(doc, "locations") {
            let id = text(place, "id");
            let been = id == here || names(&progress["visited"]).any(|place| place == id);
            node(
                id,
                "location",
                text(place, "name"),
                json!({"visited": been}),
            );
            for feature in rows(place, "features") {
                let own = feature_node(id, text(feature, "id"));
                node(
                    &own,
                    "feature",
                    text(feature, "name"),
                    json!({"hidden": feature["hidden"] == true}),
                );
                edges.push(edge(id, &own, "has_feature"));
            }
            for to in scenario_play::exits_of(campaign, id) {
                let open_to: Vec<&String> = seats
                    .iter()
                    .filter(|seat| scenario_play::way_open(campaign, id, &to, seat))
                    .collect();
                let mut way = edge(id, &to, "leads_to");
                way["data"] = json!({ "open_to": open_to });
                edges.push(way);
            }
        }
        for person in rows(doc, "npcs") {
            // Someone the players have not noticed is not in the scene for anybody.
            let place = match person["hidden"] == true {
                true => "",
                false => scenario_play::stands(campaign, person),
            };
            let mut own = mind(campaign, person, place);
            own["stands"] = json!(scenario_play::stands(campaign, person));
            node(text(person, "id"), "npc", text(person, "name"), own);
            for (at, thing) in rows(person, "hidden_things").enumerate() {
                if text(thing, "item").is_empty() {
                    let id = thing_node(text(person, "id"), at);
                    node(&id, "object", text(thing, "name"), json!({}));
                }
            }
            for (relation, to, data) in acquainted(campaign, person) {
                let mut known = edge(text(person, "id"), &to, relation);
                known["data"] = data;
                edges.push(known);
            }
        }
        let foes = scenario_play::foes_at(campaign, &here);
        for (foe, beaten) in &foes {
            if foe["hidden"] != true {
                node(
                    text(foe, "id"),
                    "enemy",
                    text(foe, "name"),
                    json!({"location": here, "hp": if *beaten { 0 } else { 1 }}),
                );
            }
        }
        for (at, fight) in rows(doc, "encounters").enumerate() {
            let down = |row: &Value| {
                names(&campaign["session"]["journey"]["down"])
                    .any(|name| name == text(row, "id") || name == text(row, "name"))
            };
            let met = |name: &str| names(&progress["met"]).any(|met| met == name);
            let foes: Vec<Value> = rows(fight, "enemies")
                .map(|foe| {
                    let (row, beaten) = scenario_play::foe_row(campaign, fight, foe);
                    let seen = [text(fight, "id"), text(&row, "id"), text(&row, "name")];
                    json!({"id": row["id"], "beaten": beaten,
                        "down": beaten || down(&row),
                        "met": seen.into_iter().any(met)})
                })
                .collect();
            let beaten = [text(fight, "id"), text(fight, "name")]
                .iter()
                .any(|name| names(&progress["defeated"]).any(|down| down == *name));
            node(
                &fight_node(at),
                "fight",
                text(fight, "name"),
                json!({"stands": scenario_play::stands(campaign, fight), "beaten": beaten,
                    "foes": foes}),
            );
        }
        for item in rows(doc, "items") {
            let id = text(item, "id");
            node(id, "object", text(item, "name"), json!({}));
            match scenario_play::holder(campaign, id) {
                // What is equipped is on show. What is packed is its owner's to know of.
                Some(owner) => {
                    let shown = looks
                        .iter()
                        .any(|row| row.seat == owner && row.shown.iter().any(|on| on == id));
                    let relation = if shown { "holds" } else { "carries" };
                    edges.push(edge(&owner, id, relation));
                }
                None => {
                    if let Some(at) = scenario_play::lies_at(campaign, item) {
                        let mut lies = edge(id, at, "located_at");
                        lies["data"] = json!({"feature": text(item, "feature")});
                        edges.push(lies);
                    }
                }
            }
        }
        for seat in &seats {
            let list = |key: &str| progress[key][seat.as_str()].clone();
            let found: Vec<&str> = names(&progress["found"][seat.as_str()]).collect();
            for item in rows(doc, "items") {
                if scenario_play::item_noticed(campaign, item, seat) {
                    edges.push(edge(seat, text(item, "id"), "noticed"));
                }
            }
            let noticed: Vec<&str> = rows(doc, "items")
                .filter(|item| {
                    [text(item, "at"), text(item, "location")].contains(&here.as_str())
                        && scenario_play::item_noticed(campaign, item, seat)
                })
                .map(|item| text(item, "id"))
                .collect();
            let name = rows(doc, "party")
                .find(|row| row["id"] == seat.as_str())
                .map_or("", |row| text(row, "name"));
            let scene = json!({"features": found, "revealed": noticed, "threat": !foes.is_empty()});
            let mut own = json!({"known_places": names(&list("known_places")).collect::<Vec<_>>(),
                "found": found, "journal": list("journal"), "read": list("read"),
                "scenes": {here.as_str(): scene}});
            let sheet = rows(doc, "party").find(|row| text(row, "id") == seat);
            for key in LOOKS {
                own[*key] = json!(sheet.map_or(Vec::new(), |row| notes(&row[*key])));
            }
            node(seat, "pc", if name.is_empty() { seat } else { name }, own);
        }
        for aim in rows(doc, "objectives") {
            let name = text(aim, "name");
            let status = scenario_play::objective_status(campaign, name);
            for seat in &seats {
                if scenario_play::pursues(campaign, seat, aim) {
                    edges.push(edge(seat, &format!("aim:{name}"), "pursues"));
                }
            }
            node(
                &format!("aim:{name}"),
                "aim",
                name,
                json!({"status": status}),
            );
        }
        for (at, row) in counts.iter().enumerate() {
            let data = json!({"who": row.who, "now": row.now});
            node(&format!("count:{at}"), "count", &row.label, data);
        }
        for row in &memories {
            let id = format!("memory:{}", row["seq"]);
            let data = json!({"place": row["place"], "words": row["words"]});
            node(&id, "memory", "", data);
            for who in rows(row, "who").filter_map(Value::as_str) {
                edges.push(edge(who, &id, "remembers"));
            }
        }
        Self {
            graph: json!({
                "current_location": here,
                "entities": nodes,
                "edges": edges,
                "facts": facts_of(campaign),
            }),
            here,
            seats,
            counts,
            looks,
            memories: memories.len(),
            rules: OnceLock::new(),
        }
    }

    pub(crate) fn node(&self, id: &str) -> &Value {
        &self.graph["entities"][id]["data"]
    }

    pub(crate) fn facts(&self) -> impl Iterator<Item = &Value> {
        rows(&self.graph, "facts")
    }

    pub(crate) fn here(&self) -> &str {
        &self.here
    }

    pub(crate) fn seats(&self) -> &[String] {
        &self.seats
    }

    /// Who has what left, what they carry, and the clocks. Reading the rules is
    /// slow, so this is done once, when a GM first looks. `campaign` is the one
    /// that this graph is in step with. A table whose rules cannot be read has none.
    pub(crate) fn rules(&self, campaign: &Value) -> &Value {
        self.rules.get_or_init(|| {
            Some(campaign)
                .filter(|campaign| campaign["scenario"].is_object())
                .and_then(|campaign| crate::gm_hand::world(campaign).ok())
                .unwrap_or_default()
        })
    }

    pub(crate) fn memories(&self) -> usize {
        self.memories
    }

    /// What someone saw and heard: (place, words), oldest first.
    pub(crate) fn remembers(&self, who: &str) -> Vec<(&str, &str)> {
        rows(&self.graph, "edges")
            .filter(|row| row["relation"] == "remembers" && row["src"] == who)
            .map(|row| &self.graph["entities"][text(row, "dst")]["data"])
            .map(|data| (self.name(text(data, "place")), text(data, "words")))
            .collect()
    }

    /// Every count that all the players may read.
    pub(crate) fn standings(&self) -> &[Standing] {
        &self.counts
    }

    /// How the players' characters look to anyone who stands with them.
    pub(crate) fn looks(&self) -> &[Looks] {
        &self.looks
    }

    /// What the author wrote of a person, such as their `personality`.
    pub(crate) fn notes_of(&self, person: &str, key: &str) -> Vec<String> {
        notes(&self.graph["entities"][person]["data"][key])
    }

    /// Whether a person has a secret that nothing has let them tell yet.
    pub(crate) fn keeps_back(&self, person: &str) -> bool {
        self.graph["entities"][person]["data"]["keeps_back"] == true
    }

    /// What a person thinks of a place that they know.
    pub(crate) fn thinks_of(&self, person: &str, place: &str) -> String {
        self.known(person, "knows_place")
            .find(|(id, _)| *id == place)
            .map_or(String::new(), |(_, data)| text(data, "note").to_string())
    }

    /// What a person sees behind the players, who do not see it.
    pub(crate) fn sees_behind(&self, person: &str) -> Vec<(String, String)> {
        self.known(person, "knows_thing")
            .filter(|(_, data)| data["where"] == "behind")
            .map(|(id, data)| (self.name(id).to_string(), text(data, "note").to_string()))
            .collect()
    }

    /// How someone looks to anyone who sees them, in the author's words.
    pub(crate) fn appearance(&self, who: &str) -> String {
        let words: Vec<String> = LOOKS
            .iter()
            .flat_map(|key| self.notes_of(who, key))
            .map(|words| words.trim_end_matches('.').to_string())
            .collect();
        words.join("; ")
    }

    /// The same without how they move.
    pub(crate) fn looks_of(&self, who: &str) -> String {
        let fields = LOOKS.iter().filter(|key| **key != "movement");
        let words = fields.flat_map(|key| self.notes_of(who, key));
        let words: Vec<String> = words
            .map(|words| words.trim_end_matches('.').to_string())
            .collect();
        words.join("; ")
    }

    pub(crate) fn known<'a>(
        &'a self,
        person: &'a str,
        relation: &'a str,
    ) -> impl Iterator<Item = (&'a str, &'a Value)> {
        rows(&self.graph, "edges")
            .filter(move |row| row["src"] == person && row["relation"] == relation)
            .map(|row| (text(row, "dst"), &row["data"]))
    }

    /// Who has a thing, in sight or out of it.
    pub(crate) fn holder_of(&self, item: &str) -> Option<&str> {
        rows(&self.graph, "edges")
            .filter(|row| row["relation"] == "holds" || row["relation"] == "carries")
            .find(|row| row["dst"] == item)
            .map(|row| text(row, "src"))
    }

    /// The places a person knows, by id: their home first.
    pub fn places_known(&self, person: &str) -> Vec<(String, Familiar)> {
        self.known(person, "knows_place")
            .map(|(id, data)| {
                let well = match text(data, "well") {
                    "home" => Familiar::Home,
                    "well" => Familiar::Well,
                    "been" => Familiar::Been,
                    "near" => Familiar::Near,
                    _ => Familiar::HeardOf,
                };
                (id.to_string(), well)
            })
            .collect()
    }

    /// The people a person knows of, those they are tied to first.
    pub fn people_known(&self, person: &str) -> Vec<Acquaintance> {
        let places = self.places_known(person);
        self.known(person, "knows_person")
            .map(|(id, data)| {
                let home = text(&self.graph["entities"][id]["data"], "home");
                let known = places.iter().any(|(place, _)| place == home);
                Acquaintance {
                    id: id.to_string(),
                    name: self.name(id).to_string(),
                    feels: text(data, "feels").to_string(),
                    tie: text(data, "tie").to_string(),
                    both: text(data, "both").to_string(),
                    home: if known { self.name(home) } else { "" }.to_string(),
                }
            })
            .collect()
    }

    /// The names a person may use though the players have not learned them.
    pub(crate) fn names_known(&self, person: &str) -> Vec<String> {
        let places = self.places_known(person).into_iter().map(|(id, _)| id);
        let people = self.people_known(person).into_iter().map(|row| row.id);
        let behind = self
            .known(person, "knows_thing")
            .filter(|(_, data)| data["where"] == "behind")
            .map(|(id, _)| id.to_string());
        places
            .chain(people)
            .chain(behind)
            .map(|id| scenario_play::bare_name(self.name(&id)).to_string())
            .filter(|name| !name.is_empty())
            .collect()
    }

    /// Every node one person reaches: where they stand, who and what is in
    /// sight, and what they have learned.
    pub fn reach(&self, knower: &str) -> BTreeSet<String> {
        evidence_walk::evidence_of_campaign(&self.graph, knower)
            .into_iter()
            .chain(self.known(knower, "carries").map(|(id, _)| id.to_string()))
            .collect()
    }

    /// The things a person knows of that the players have not come across, each
    /// with where it is: on the person, or where the author's words for them put
    /// it. Being in the same place shows nobody a hidden thing.
    pub(crate) fn things_known(&self, person: &str) -> Vec<(String, String)> {
        let scene = self.scene();
        let carried = self
            .known(person, "carries")
            .map(|(id, _)| (id, "on them, out of sight".to_string()));
        let told_of = self.known(person, "knows_thing");
        let told_of = told_of.filter(|(_, data)| data["where"] != "behind");
        let told_of = told_of.map(|(id, data)| {
            if !text(data, "where").is_empty() {
                let at = match (text(data, "where"), self.name(text(data, "at"))) {
                    ("carried", _) => "on them, out of sight".to_string(),
                    (_, "") => "put away where only they know".to_string(),
                    (_, place) => format!("put away at {place}"),
                };
                let note = text(data, "note");
                let more = if note.is_empty() { "" } else { ". " };
                return (id, format!("{at}{more}{note}"));
            }
            let lies = self.known(id, "located_at").next();
            let at = lies.map_or(String::new(), |(place, data)| {
                let feature = feature_node(place, text(data, "feature"));
                match (self.name(&feature), self.name(place)) {
                    ("", place) => format!("at {place}"),
                    (feature, place) => format!("at {place}, by {feature}"),
                }
            });
            (id, at)
        });
        let mut out: Vec<(String, String)> = Vec::new();
        for (id, at) in carried.chain(told_of) {
            let name = self.name(id).to_string();
            if !scene.contains(id) && !name.is_empty() && !out.iter().any(|row| row.0 == name) {
                out.push((name, at));
            }
        }
        out
    }

    /// What every player reaches, which is all a line read to the table may use.
    pub fn scene(&self) -> BTreeSet<String> {
        let mut seats = self.seats.iter().map(|seat| self.reach(seat));
        let first = seats.next().unwrap_or_default();
        seats.fold(first, |open, other| {
            open.intersection(&other).cloned().collect()
        })
    }

    pub fn feature(&self, id: &str) -> String {
        feature_node(&self.here, id)
    }

    pub fn name(&self, id: &str) -> &str {
        text(&self.graph["entities"][id], "name")
    }

    /// Whether this is someone in the story who is here now.
    pub fn stands_here(&self, person: &str) -> bool {
        let row = &self.graph["entities"][person];
        row["kind"] == "npc" && !self.here.is_empty() && row["data"]["location"] == *self.here
    }

    /// Everyone in the story, wherever they are.
    pub fn people(&self) -> Vec<&str> {
        let nodes = self.graph["entities"].as_object().into_iter().flatten();
        nodes
            .filter(|(_, row)| row["kind"] == "npc")
            .map(|(id, _)| id.as_str())
            .collect()
    }

    /// All that one person may tell: what the author gave them, and the facts
    /// they have been taught.
    pub fn may_say(&self, person: &str) -> Vec<String> {
        let mut out = notes(&self.graph["entities"][person]["data"]["knowledge"]);
        let reached = self.reach(person);
        for fact in rows(&self.graph, "facts") {
            let told = text(fact, "text");
            if reached.contains(text(fact, "id")) && !told.is_empty() {
                out.push(told.to_string());
            }
        }
        out
    }

    /// Runs of words from what other people know and this one does not.
    /// `own` is everything this person was given, in lower case.
    fn secrets_from(&self, person: &str, own: &str) -> Vec<String> {
        let reached = self.reach(person);
        let others = self
            .people()
            .into_iter()
            .filter(|other| *other != person)
            .flat_map(|other| self.may_say(other));
        let unlearned = rows(&self.graph, "facts")
            .filter(|fact| !reached.contains(text(fact, "id")))
            .map(|fact| text(fact, "text").to_string());
        others
            .chain(unlearned)
            .flat_map(|line| spans(&line))
            .filter(|span| !own.contains(span.as_str()))
            .collect()
    }

    /// `words` as a reply may be read out when `person` answers, or when nobody
    /// does. `told` is all that the model was given. What it could not know goes:
    /// a name nobody has said, another person's secret, and a line spoken by
    /// anyone but the one who was asked. So does someone who is somewhere else,
    /// and what the players have just `read`.
    pub fn grounded(&self, words: &str, person: Option<&str>, told: &str, read: &str) -> String {
        let told = told.to_lowercase();
        let secrets = person.map_or(Vec::new(), |person| self.secrets_from(person, &told));
        let silent: Vec<&str> = self
            .people()
            .into_iter()
            .filter(|other| Some(*other) != person)
            .chain(self.seats.iter().map(String::as_str))
            .map(|id| self.name(id))
            .filter(|name| !name.is_empty())
            .collect();
        let absent: Vec<&str> = self
            .people()
            .into_iter()
            .filter(|other| !self.stands_here(other))
            .map(|id| self.name(id))
            .filter(|name| !name.is_empty())
            .collect();
        let speaker = person.map(|person| self.name(person));
        let already = plain(read);
        let read: Vec<String> = sentences(read).iter().map(|row| plain(row)).collect();
        let lines: Vec<String> = words
            .lines()
            .filter(|line| !silent.iter().any(|name| speaks(line, name)))
            .map(|line| {
                // A small model may write a speech with a name and a colon, and
                // no quotation marks. All of it is said then, and none is told.
                let bare = !line.contains(['"', '“', '”'])
                    && speaker.is_some_and(|name| speaks(line, name));
                let mut quoted = false;
                let mut kept = String::new();
                // Whether a speech is still open in what is kept so far.
                let mut open = false;
                for sentence in &sentences(line) {
                    let before = quoted;
                    let stays = {
                        let (narrated, speech) = match bare {
                            true => (String::new(), sentence.clone()),
                            false => parted(sentence, &mut quoted),
                        };
                        let speech = plain(&speech);
                        let words = plain(sentence);
                        // One word alone, such as "Yes", may be said again.
                        let again = (words.contains(' ') && read.contains(&words))
                            || (speech.matches(' ').count() > 1 && already.contains(&speech));
                        !again
                            && !absent.iter().any(|name| is_shown(&narrated, name))
                            && !secrets
                                .iter()
                                .any(|span| phrase_in_sentence(sentence, span))
                            && unheard(sentence, &told).is_empty()
                    };
                    if !stays {
                        continue;
                    }
                    // A cut sentence may have held the mark that ends a speech,
                    // or the one that begins it.
                    match (open, before) {
                        (true, false) => {
                            kept.truncate(kept.trim_end().len());
                            kept.push('"');
                            kept.push_str(sentence);
                        }
                        (false, true) => {
                            kept.push_str(" \"");
                            kept.push_str(sentence.trim_start());
                        }
                        _ => kept.push_str(sentence),
                    }
                    open = quoted;
                }
                closed(kept.trim())
            })
            .collect();
        let mut out = lines
            .iter()
            .map(|line| speaker.map_or(line.as_str(), |name| unquoted(line, name)))
            .collect::<Vec<_>>()
            .join("\n");
        while out.contains("\n\n\n") {
            out = out.replace("\n\n\n", "\n\n");
        }
        out.trim().to_string()
    }
}

/// The sentences of a line, each with the quotation mark that closes it.
fn sentences(line: &str) -> Vec<String> {
    const SHORT: &[&str] = &["Mr", "Mrs", "Ms", "Dr", "St"];
    let mut out = Vec::new();
    let mut now = String::new();
    let mut quoted = false;
    let mut rest = line.chars().peekable();
    while let Some(c) = rest.next() {
        now.push(c);
        quoted ^= c == '"';
        if !matches!(c, '.' | '!' | '?' | '…') {
            continue;
        }
        let word = now.trim_end_matches('.').rsplit(' ').next().unwrap_or("");
        if c == '.' && SHORT.contains(&word) {
            continue;
        }
        while let Some(more) = rest.next_if(|next| {
            matches!(next, '.' | '!' | '?' | '…' | '”' | '’' | ')') || (*next == '"' && quoted)
        }) {
            quoted ^= more == '"';
            now.push(more);
        }
        out.push(std::mem::take(&mut now));
    }
    if !now.trim().is_empty() {
        out.push(now);
    }
    out
}

/// The words of a sentence, for telling whether two are the same.
fn plain(sentence: &str) -> String {
    sentence
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A sentence's own words, and the words that someone speaks in it. `quoted`
/// says whether a speech is still open, from one sentence of a line to the next.
fn parted(sentence: &str, quoted: &mut bool) -> (String, String) {
    let (mut narrated, mut speech) = (String::new(), String::new());
    for c in sentence.chars() {
        match c {
            '"' => *quoted = !*quoted,
            '“' => *quoted = true,
            '”' => *quoted = false,
            _ if *quoted => speech.push(c),
            _ => narrated.push(c),
        }
    }
    (narrated, speech)
}

/// A line that is all in quotation marks and tells of its own speaker is
/// narration, which a small model sometimes writes as speech.
fn unquoted<'a>(line: &'a str, name: &str) -> &'a str {
    let last = name.split_whitespace().last().unwrap_or(name);
    let inside = line
        .strip_prefix('"')
        .and_then(|line| line.strip_suffix('"'))
        .filter(|inside| !inside.contains('"') && inside.starts_with(last));
    inside.unwrap_or(line)
}

/// Whether narration shows a person, rather than something of theirs: "Maren
/// waits", but not "Maren's cottage".
fn is_shown(narrated: &str, name: &str) -> bool {
    let last = name.split_whitespace().last().unwrap_or(name);
    // "Halven is not here" shows nobody, and neither does "you do not see Halven".
    let away = [
        "not here",
        "n't here",
        "nowhere",
        "elsewhere",
        "not see",
        "n't see",
        "cannot see",
        "cannot tell",
        "can't tell",
        "not know where",
        "n't know where",
        "no sign of",
        // What a player knows of someone is told, not shown.
        "you know",
    ];
    let narrated = &narrated.replace('’', "'");
    if away.iter().any(|words| narrated.contains(words)) {
        return false;
    }
    narrated
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
        .any(|word| word == last)
}

/// Whether a line of the reply is this person's speech, after their name and a colon.
fn speaks(line: &str, name: &str) -> bool {
    let line = line.trim_start_matches(|c: char| !c.is_alphanumeric());
    line.split_once(':').is_some_and(|(who, _)| {
        let who = who.trim().to_lowercase();
        let name = name.to_lowercase();
        who == name || name.split_whitespace().last() == Some(who.as_str())
    })
}

/// A line that lost a sentence, with its quotation mark put back. Nothing is
/// left of a line that has no words.
fn closed(line: &str) -> String {
    let said = line.rsplit_once('"').map_or(line, |(_, said)| said);
    let odd = line.matches('"').count() % 2 == 1;
    if odd && !said.chars().any(char::is_alphanumeric) {
        let before = line[..line.len() - said.len() - 1].trim_end();
        let bare = before.ends_with(':') || !before.chars().any(char::is_alphanumeric);
        return if bare { String::new() } else { before.into() };
    }
    match odd {
        true => format!("{line}\""),
        false => line.into(),
    }
}

/// Runs of four words in a line, which are enough to tell a secret by. A run of
/// small words is in every sentence, so it tells nothing.
fn spans(line: &str) -> Vec<String> {
    let line = line.to_lowercase();
    let words: Vec<&str> = line
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .collect();
    words
        .windows(4)
        .filter(|run| run.iter().filter(|word| word.len() > 3).count() > 1)
        .map(|run| run.join(" "))
        .collect()
}

/// The names in a sentence that `told` does not hold. The first word of a
/// sentence has a capital for no reason of its own, so it is not read.
pub(crate) fn unheard(sentence: &str, told: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut opening = true;
    // "the Drift—just one mark" is five words, not four.
    let sentence = sentence.replace('—', " — ");
    for word in sentence.split_whitespace() {
        let quoted = word.starts_with(['"', '“', '‘', '\'', '(']);
        let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
        let bare = bare.split(['\'', '’']).next().unwrap_or(bare);
        let base = bare.to_lowercase();
        let name = bare.chars().next().is_some_and(char::is_uppercase)
            && base.chars().count() > 2
            && !opening
            && !quoted;
        if name && !told.contains(&base) && !out.iter().any(|had| had == bare) {
            out.push(bare.to_string());
        }
        opening = word.ends_with(['.', '!', '?', ':', '…', '—', '"', '”']);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn village() -> Value {
        let scenario = json!({
            "locations": [
                {"id": "square", "name": "The Square", "exits": ["bridge"],
                 "features": [{"id": "well", "name": "The Well"},
                              {"id": "door", "name": "A Low Door", "hidden": true}]},
                {"id": "bridge", "name": "The Bridge"}],
            "npcs": [
                {"id": "maren", "name": "Old Maren", "location": "square",
                 "knowledge": ["the cold began three nights ago"]},
                {"id": "wren", "name": "Wren", "location": "bridge",
                 "knowledge": ["a warm stone can drive the guardian back"]}],
            "items": [{"id": "key", "name": "A Key", "at": "square", "feature": "door"}],
            "encounters": [{"id": "wolves", "location": "square",
                            "enemies": [{"id": "wolf", "name": "A Wolf"}]}],
            "party": [{"id": "ada", "name": "Ada"}, {"id": "bram", "name": "Bram"}]});
        json!({
            "current_location": "square", "seats": ["ada", "bram"], "scenario": scenario,
            "facts": [{"id": "oath", "text": "The guard swore an oath at the shrine.",
                       "known_by": ["ada"]}],
            "progress": {"found": {"ada": ["door"], "bram": []}, "held": {}, "moved": {},
                         "known_places": {"ada": ["square"], "bram": ["square"]}}})
    }

    #[test]
    fn the_scene_holds_what_every_player_reaches() {
        let graph = SceneGraph::of(&village());
        let scene = graph.scene();
        for open in ["square", "square#well", "maren", "wolf", "ada", "bram"] {
            assert!(scene.contains(open), "{open}: {scene:?}");
        }
        for shut in ["square#door", "key", "wren", "bridge", "oath"] {
            assert!(!scene.contains(shut), "{shut}: {scene:?}");
        }
        assert!(graph.reach("ada").contains("oath"));
        assert!(graph.reach("ada").contains("key"));
    }

    #[test]
    fn a_screen_shows_what_its_player_reaches() {
        let mut campaign = village();
        let shown = |campaign: &Value, seat: &str| {
            let graph = SceneGraph::of(campaign);
            let view = graph.view(campaign, seat);
            let reach = graph.reach(seat);
            let ids = |list: &Value| -> Vec<String> {
                let rows = list.as_array().into_iter().flatten();
                rows.map(|row| text(row, "id").to_string()).collect()
            };
            for id in ids(&view["present"])
                .into_iter()
                .chain(ids(&view["items"]))
                .chain(ids(&view["held"]))
                .chain(ids(&view["places"]))
            {
                assert!(
                    reach.contains(&id),
                    "{seat} sees {id} and does not reach it"
                );
            }
            (ids(&view["location"]["features"]), ids(&view["items"]))
        };
        let (well, door, key) = ("well", "door", "key");
        assert_eq!(shown(&campaign, "ada").0, [well, door]);
        assert_eq!(shown(&campaign, "ada").1, [key]);
        assert_eq!(shown(&campaign, "bram").0, [well]);
        assert!(shown(&campaign, "bram").1.is_empty());
        // What one player takes lies there for nobody.
        campaign["progress"]["held"]["key"] = json!("bram");
        assert!(shown(&campaign, "ada").1.is_empty());
    }

    #[test]
    fn a_fact_kept_for_the_gm_is_told_to_nobody() {
        let mut campaign = village();
        campaign["facts"] = json!([
            {"id": "plot", "text": "The mayor is a ghost.", "known_by": ["ada", "bram"],
             "gm_only": true},
            {"id": "toll", "text": "The bridge has a toll.", "known_by": "ada, bram"}]);
        let graph = SceneGraph::of(&campaign);
        let shared = graph.shared(&campaign);
        let told: Vec<&str> = rows(&shared, "facts").map(|row| text(row, "id")).collect();
        assert_eq!(told, ["toll"]);
        let hidden = graph.unspoken(&campaign);
        assert!(
            hidden.contains(&"mayor is a ghost".to_string()),
            "{hidden:?}"
        );
        // A line of names is read as a list of who knows it.
        assert!(graph.reach("bram").contains("toll"));
    }

    #[test]
    fn a_downed_foe_shows_its_health_once_it_is_defeated() {
        let mut campaign = village();
        campaign["scenario"]["encounters"][0]["enemies"][0]["hp"] = json!(7);
        campaign["progress"]["met"] = json!(["wolves"]);
        campaign["session"] = json!({"journey": {"down": ["wolf"]}});
        let look = |campaign: &Value| {
            let graph = SceneGraph::of(campaign);
            let card = graph.codex(campaign, "ada")["enemies"][0].clone();
            let scene = crate::gm_desk::table_scene(campaign, &graph);
            let wolf = rows(&scene, "entities").find(|row| row["id"] == "wolf");
            (card["hp"].clone(), wolf.unwrap()["alive"].clone())
        };
        assert_eq!(look(&campaign), (Value::Null, json!(false)));
        campaign["progress"]["defeated"] = json!(["wolf"]);
        assert_eq!(look(&campaign), (json!(7), json!(false)));
    }

    #[test]
    fn what_was_used_up_lies_nowhere() {
        let mut campaign = village();
        campaign["scenario"]["play"] = json!({"items": [{"id": "key"}]});
        campaign["session"] = json!({"journey": {"opened": ["item:key"], "items": []}});
        let graph = SceneGraph::of(&campaign);
        assert!(graph.known("key", "located_at").next().is_none());
        assert_eq!(graph.view(&campaign, "ada")["items"], json!([]));
    }

    #[test]
    fn a_person_says_only_what_they_know() {
        let graph = SceneGraph::of(&village());
        assert_eq!(graph.may_say("maren"), ["the cold began three nights ago"]);
        let told = "Old Maren. The cold began three nights ago. Ada. Bram. The Square.";
        let words = "Maren: \"The cold began three nights ago. A warm stone can drive the \
                     guardian back. Ask Captain Holt.\"\nWren: \"I am here too.\"\nAda: \"Thank you.\"\nShe nods.";
        assert_eq!(
            graph.grounded(words, Some("maren"), told, ""),
            "Maren: \"The cold began three nights ago.\"\nShe nods."
        );
        // Nobody was asked, so nobody answers.
        assert_eq!(
            graph.grounded("Smoke drifts.\nMaren: \"Go home.\"", None, told, ""),
            "Smoke drifts."
        );
    }

    #[test]
    fn a_reply_shows_nobody_from_elsewhere_and_repeats_nothing() {
        let graph = SceneGraph::of(&village());
        let told = "Old Maren. Ask Wren, at the bridge. Wren's cloak.";
        let said = |words: &str, read: &str| graph.grounded(words, Some("maren"), told, read);
        // Wren may be spoken of, and may own things. She may not be shown.
        let words = "Maren looks up. \"Wren is at the bridge.\" Wren sits by the well. Wren's \
                     cloak lies here.";
        assert_eq!(
            said(words, ""),
            "Maren looks up. \"Wren is at the bridge.\" Wren's cloak lies here."
        );
        assert_eq!(
            said(
                "\"Three nights now,\" Maren says. \"Ask Wren.\" Maren looks away.",
                "\"Three nights now,\" Maren says. \"Ask Wren.\""
            ),
            "Maren looks away."
        );
        assert_eq!(
            said("\"Three nights now,\" she repeats.", "Three nights now."),
            ""
        );
        assert!(unheard("You feel the Drift—just one mark.", "drift 1 of 6").is_empty());
        assert_eq!(
            sentences("Mr. Knott nods. \"Go... now!\" He sits."),
            ["Mr. Knott nods.", " \"Go...", " now!\"", " He sits."]
        );
    }

    #[test]
    fn a_note_says_what_its_owner_is_to_another_only_when_it_says_no_more() {
        assert_eq!(
            role_of("sister of Guard Halven", "Guard Halven"),
            Some("sister")
        );
        assert_eq!(role_of("Brother of Wren.", "Wren"), Some("Brother"));
        for more in [
            "sister of Maren",
            "warms to anyone who has helped Wren",
            "has been afraid for years of Wren",
            "of Wren",
        ] {
            assert_eq!(role_of(more, "Wren"), None, "{more}");
        }
    }

    #[test]
    fn a_cut_leaves_speech_and_telling_apart() {
        let graph = SceneGraph::of(&village());
        let said = |words: &str| graph.grounded(words, Some("maren"), "maren", "Take it.");
        assert_eq!(
            said("\"You have the stone. Take it.\" She steps aside."),
            "\"You have the stone.\" She steps aside."
        );
        assert_eq!(
            said("She nods. \"Take it. Keep it warm.\" She waits."),
            "She nods. \"Keep it warm.\" She waits."
        );
        assert_eq!(
            said("Wren is not here, and you cannot see her."),
            "Wren is not here, and you cannot see her."
        );
        for told in [
            "You do not see Wren, and you cannot tell from here how Wren is now.",
            "You don’t know where Wren went.",
            "The only thing you know is that the party rescued Wren.",
        ] {
            assert_eq!(graph.grounded(told, None, "maren wren", ""), told);
        }
    }

    #[test]
    fn a_speech_without_quotation_marks_may_name_someone_elsewhere() {
        let graph = SceneGraph::of(&village());
        let said = |words: &str| graph.grounded(words, Some("maren"), "maren wren", "");
        for speech in ["Maren: Wren is my friend.", "Old Maren: Go. Wren keeps it."] {
            assert_eq!(said(speech), speech);
        }
        // Telling still shows nobody from elsewhere, and a secret stays one.
        assert_eq!(said("Wren steps closer."), "");
        assert_eq!(
            said("Maren: Go. A warm stone can drive the guardian back."),
            "Maren: Go."
        );
    }

    #[test]
    fn someone_who_left_is_not_here() {
        let mut campaign = village();
        assert!(SceneGraph::of(&campaign).stands_here("maren"));
        campaign["progress"]["moved"]["maren"] = json!("");
        assert!(!SceneGraph::of(&campaign).stands_here("maren"));
    }

    fn neighbors() -> Value {
        let mut campaign = village();
        let doc = &mut campaign["scenario"];
        doc["locations"] = json!([
            {"id": "square", "name": "The Square", "exits": ["bridge", "crypt"],
             "exit_locks": {"crypt": {"hint": "Barred."}}},
            {"id": "bridge", "name": "The Bridge", "exits": ["square", "hollow"]},
            {"id": "hollow", "name": "The Hollow", "exits": ["bridge"]},
            {"id": "crypt", "name": "The Crypt", "exits": ["square"]}]);
        doc["npcs"] = json!([
            {"id": "maren", "name": "Old Maren", "location": "square",
             "knowledge": "the cold came out of the Hollow"},
            {"id": "halven", "name": "Guard Halven", "location": "bridge",
             "relationships": ["brother of Wren", "warms to anyone who has helped Wren"],
             "knowledge": ["knows nothing of the Square"]},
            {"id": "wren", "name": "Wren", "location": "crypt"},
            {"id": "spy", "name": "Old Finch", "location": "bridge", "hidden": true}]);
        campaign
    }

    #[test]
    fn a_person_knows_their_neighborhood_and_nothing_behind_a_lock() {
        let graph = SceneGraph::of(&neighbors());
        let places = |who: &str| graph.places_known(who);
        let place = |id: &str, well| (id.to_string(), well);
        assert_eq!(
            places("maren"),
            [
                place("square", Familiar::Home),
                place("bridge", Familiar::Near),
                place("hollow", Familiar::HeardOf)
            ]
        );
        // The author says that Halven does not know the square, one step away.
        assert_eq!(
            places("halven"),
            [
                place("bridge", Familiar::Home),
                place("hollow", Familiar::Near)
            ]
        );
        let known = |who: &str| -> Vec<String> {
            let rows = graph.people_known(who).into_iter();
            rows.map(|row| format!("{}|{}|{}", row.id, row.tie, row.home))
                .collect()
        };
        assert_eq!(known("maren"), ["halven||The Bridge"]);
        assert_eq!(
            known("halven"),
            ["wren|brother of Wren; warms to anyone who has helped Wren|"]
        );
        // None of it widens what the players may be told.
        assert!(!graph.reach("maren").contains("bridge"));
        assert!(!graph.scene().contains("bridge"));
    }

    #[test]
    fn a_hidden_thing_is_known_only_to_who_carries_it_or_was_told() {
        let mut campaign = neighbors();
        campaign["scenario"]["npcs"][1]["location"] = json!("square");
        campaign["scenario"]["npcs"][1]["knowledge"] =
            json!(["the Silver Coin is behind the well"]);
        campaign["scenario"]["locations"][0]["features"] =
            json!([{"id": "well", "name": "The Well", "hidden": true}]);
        campaign["scenario"]["items"] = json!([
            {"id": "coin", "name": "A Silver Coin", "at": "square", "feature": "well"},
            {"id": "knife", "name": "A Small Knife", "held_by": "maren"}]);
        let graph = SceneGraph::of(&campaign);
        let coin = |at: &str| vec![("A Silver Coin".to_string(), at.to_string())];
        let knife = ("A Small Knife".to_string(), "on them, out of sight".into());
        // Both stand in the square. Neither sees what the other knows of.
        assert_eq!(graph.things_known("maren"), [knife]);
        assert_eq!(
            graph.things_known("halven"),
            coin("at The Square, by The Well")
        );
        for who in ["ada", "bram", "halven"] {
            assert!(!graph.reach(who).contains("knife"), "{who}");
        }
        assert!(!graph.reach("maren").contains("coin"));
        // Once every player has found the well, the coin is in plain sight.
        campaign["progress"]["found"] = json!({"ada": ["well"], "bram": ["well"]});
        assert!(SceneGraph::of(&campaign).things_known("halven").is_empty());
    }

    #[test]
    fn a_shared_family_name_is_nobodys() {
        let doc = json!({"npcs": [
            {"id": "vittorio", "name": "Vittorio Macario"},
            {"id": "gabriela", "name": "Gabriela Macario"},
            {"id": "knott", "name": "Mr. Steven Knott"}]});
        assert!(person_named(&doc, "head of the Macario family").is_empty());
        assert_eq!(person_named(&doc, "Vittorio's wife"), ["vittorio"]);
        assert_eq!(person_named(&doc, "Old Mr. Knott pays"), ["knott"]);
    }
}
